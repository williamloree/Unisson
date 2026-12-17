//! Moteur temps réel : relie les périphériques (`cpal`) aux traitements.
//!
//! Les flux `cpal` ne sont pas `Send` sur toutes les plateformes : ils sont
//! créés et détruits dans un thread dédié. L'encodage tourne dans un second
//! thread pour ne jamais bloquer le rappel de capture ; le décodage et le
//! mixage s'effectuent à la demande du rappel de lecture, cadencé par
//! l'horloge de la carte son.

use cpal::traits::{DeviceTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use parking_lot::Mutex;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::sync::Arc;
use std::thread::JoinHandle;
use tracing::{error, info, warn};
use unisson_protocol::{SessionId, VoiceDown, VoiceUp, DEFAULT_BITRATE, FRAME_SAMPLES, SAMPLE_RATE};

use crate::codec::Encoder;
use crate::devices::{find_input, find_output};
use crate::dsp::{level_db, soft_clip, Denoiser, VoiceGate};
use crate::mixer::Mixer;
use crate::resample::Resampler;

/// Session fictive utilisée pour s'écouter soi-même (test du micro).
pub const LOOPBACK_SESSION: SessionId = u32::MAX;

/// Reçoit chaque paquet encodé à envoyer au serveur.
pub type PacketSink = Arc<dyn Fn(VoiceUp) + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InputMode {
    VoiceActivity,
    PushToTalk,
}

#[derive(Default)]
struct AtomicF32(AtomicU32);

impl AtomicF32 {
    fn new(v: f32) -> Self {
        Self(AtomicU32::new(v.to_bits()))
    }
    fn load(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
    fn store(&self, v: f32) {
        self.0.store(v.to_bits(), Ordering::Relaxed)
    }
}

/// Réglages modifiables à chaud et mesures publiées par le moteur.
pub struct Controls {
    muted: AtomicBool,
    deafened: AtomicBool,
    ptt_pressed: AtomicBool,
    mode: AtomicU8,
    vad_threshold_db: AtomicF32,
    noise_suppression: AtomicBool,
    input_gain: AtomicF32,
    output_volume: AtomicF32,
    bitrate: AtomicU32,
    loopback: AtomicBool,
    transmit_allowed: AtomicBool,
    level_db: AtomicF32,
    transmitting: AtomicBool,
    device_error: AtomicBool,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            transmit_allowed: AtomicBool::new(true),
            muted: AtomicBool::new(false),
            deafened: AtomicBool::new(false),
            ptt_pressed: AtomicBool::new(false),
            mode: AtomicU8::new(0),
            vad_threshold_db: AtomicF32::new(-45.0),
            noise_suppression: AtomicBool::new(true),
            input_gain: AtomicF32::new(1.0),
            output_volume: AtomicF32::new(1.0),
            bitrate: AtomicU32::new(DEFAULT_BITRATE),
            loopback: AtomicBool::new(false),
            level_db: AtomicF32::new(-100.0),
            transmitting: AtomicBool::new(false),
            device_error: AtomicBool::new(false),
        }
    }
}

impl Controls {
    pub fn set_muted(&self, v: bool) {
        self.muted.store(v, Ordering::Relaxed)
    }
    pub fn muted(&self) -> bool {
        self.muted.load(Ordering::Relaxed)
    }
    pub fn set_deafened(&self, v: bool) {
        self.deafened.store(v, Ordering::Relaxed)
    }
    pub fn deafened(&self) -> bool {
        self.deafened.load(Ordering::Relaxed)
    }
    pub fn set_ptt_pressed(&self, v: bool) {
        self.ptt_pressed.store(v, Ordering::Relaxed)
    }
    pub fn set_mode(&self, mode: InputMode) {
        self.mode.store(mode as u8, Ordering::Relaxed)
    }
    pub fn mode(&self) -> InputMode {
        if self.mode.load(Ordering::Relaxed) == InputMode::PushToTalk as u8 {
            InputMode::PushToTalk
        } else {
            InputMode::VoiceActivity
        }
    }
    pub fn set_vad_threshold_db(&self, v: f32) {
        self.vad_threshold_db.store(v.clamp(-90.0, 0.0))
    }
    pub fn set_noise_suppression(&self, v: bool) {
        self.noise_suppression.store(v, Ordering::Relaxed)
    }
    pub fn set_input_gain(&self, v: f32) {
        self.input_gain.store(v.clamp(0.0, 4.0))
    }
    pub fn set_output_volume(&self, v: f32) {
        self.output_volume.store(v.clamp(0.0, 2.0))
    }
    pub fn set_bitrate(&self, v: u32) {
        self.bitrate.store(v, Ordering::Relaxed)
    }
    /// S'entendre soi-même au lieu d'émettre (test du micro).
    pub fn set_loopback(&self, v: bool) {
        self.loopback.store(v, Ordering::Relaxed)
    }
    pub fn loopback(&self) -> bool {
        self.loopback.load(Ordering::Relaxed)
    }
    /// Autorise l'émission (ex. : présent dans un salon où l'on peut parler).
    /// Le niveau du micro reste mesuré même quand l'émission est bloquée.
    pub fn set_transmit_allowed(&self, v: bool) {
        self.transmit_allowed.store(v, Ordering::Relaxed)
    }
    /// Niveau du micro après traitement, en dBFS.
    pub fn level_db(&self) -> f32 {
        self.level_db.load()
    }
    /// La voix est-elle en cours d'émission ?
    pub fn transmitting(&self) -> bool {
        self.transmitting.load(Ordering::Relaxed)
    }
    /// Un périphérique a signalé une erreur (débranché, par exemple).
    pub fn take_device_error(&self) -> bool {
        self.device_error.swap(false, Ordering::Relaxed)
    }
}

/// Résultat de l'ouverture des périphériques.
#[derive(Debug, Clone, serde::Serialize)]
pub struct StartReport {
    /// Nom du micro ouvert, ou message d'erreur.
    pub input: Result<String, String>,
    pub output: Result<String, String>,
}

struct Running {
    stop: mpsc::Sender<()>,
    thread: JoinHandle<()>,
}

pub struct AudioEngine {
    controls: Arc<Controls>,
    mixer: Arc<Mutex<Mixer>>,
    sink: Arc<Mutex<Option<PacketSink>>>,
    running: Option<Running>,
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioEngine {
    pub fn new() -> Self {
        Self {
            controls: Arc::new(Controls::default()),
            mixer: Arc::new(Mutex::new(Mixer::new())),
            sink: Arc::new(Mutex::new(None)),
            running: None,
        }
    }

    pub fn controls(&self) -> &Arc<Controls> {
        &self.controls
    }

    pub fn mixer(&self) -> &Arc<Mutex<Mixer>> {
        &self.mixer
    }

    /// Destination des paquets encodés (`None` : rien n'est émis).
    pub fn set_sink(&self, sink: Option<PacketSink>) {
        *self.sink.lock() = sink;
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Transmet un paquet reçu au mixeur.
    pub fn push_voice(&self, packet: VoiceDown) {
        self.mixer.lock().push(packet);
    }

    /// Ouvre les périphériques (nom exact, ou défaut si `None`/introuvable).
    /// Redémarre le moteur s'il tournait déjà.
    pub fn start(&mut self, input: Option<&str>, output: Option<&str>) -> StartReport {
        self.stop();
        let (report_tx, report_rx) = mpsc::channel();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let input = input.map(str::to_string);
        let output = output.map(str::to_string);
        let controls = self.controls.clone();
        let mixer = self.mixer.clone();
        let sink = self.sink.clone();

        let thread = std::thread::Builder::new()
            .name("unisson-audio".into())
            .spawn(move || {
                let (in_stream, in_report) = open_input(input.as_deref(), &controls, &mixer, &sink);
                let (out_stream, out_report) = open_output(output.as_deref(), &controls, &mixer);
                let _ = report_tx.send(StartReport {
                    input: in_report,
                    output: out_report,
                });
                // Les flux vivent jusqu'à la demande d'arrêt.
                let _ = stop_rx.recv();
                drop(in_stream);
                drop(out_stream);
            })
            .expect("création du thread audio");

        let report = report_rx.recv().unwrap_or(StartReport {
            input: Err("thread audio interrompu".into()),
            output: Err("thread audio interrompu".into()),
        });
        self.running = Some(Running {
            stop: stop_tx,
            thread,
        });
        match &report.input {
            Ok(name) => info!(device = %name, "micro ouvert"),
            Err(e) => warn!(error = %e, "micro indisponible"),
        }
        match &report.output {
            Ok(name) => info!(device = %name, "sortie audio ouverte"),
            Err(e) => warn!(error = %e, "sortie audio indisponible"),
        }
        report
    }

    pub fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            let _ = running.stop.send(());
            let _ = running.thread.join();
        }
        self.controls.transmitting.store(false, Ordering::Relaxed);
        self.controls.level_db.store(-100.0);
    }
}

impl Drop for AudioEngine {
    fn drop(&mut self) {
        self.stop();
    }
}

fn describe(device: &cpal::Device) -> String {
    device.name().unwrap_or_else(|_| "périphérique sans nom".into())
}

fn open_input(
    name: Option<&str>,
    controls: &Arc<Controls>,
    mixer: &Arc<Mutex<Mixer>>,
    sink: &Arc<Mutex<Option<PacketSink>>>,
) -> (Option<cpal::Stream>, Result<String, String>) {
    let Some((device, _)) = find_input(name) else {
        return (None, Err("aucun micro détecté".into()));
    };
    let supported = match device.default_input_config() {
        Ok(c) => c,
        Err(e) => return (None, Err(format!("{} : {e}", describe(&device)))),
    };
    let config = supported.config();
    let (tx, rx) = mpsc::sync_channel::<Vec<f32>>(64);
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build_input::<f32>(&device, &config, tx, controls.clone()),
        SampleFormat::I16 => build_input::<i16>(&device, &config, tx, controls.clone()),
        SampleFormat::U16 => build_input::<u16>(&device, &config, tx, controls.clone()),
        SampleFormat::I32 => build_input::<i32>(&device, &config, tx, controls.clone()),
        other => Err(format!("format d'échantillon non pris en charge : {other}")),
    };
    let stream = match stream.and_then(|s| s.play().map(|_| s).map_err(|e| e.to_string())) {
        Ok(s) => s,
        Err(e) => return (None, Err(format!("{} : {e}", describe(&device)))),
    };

    let controls = controls.clone();
    let mixer = mixer.clone();
    let sink = sink.clone();
    let rate = config.sample_rate.0;
    let spawned = std::thread::Builder::new()
        .name("unisson-capture".into())
        .spawn(move || capture_worker(rx, rate, controls, mixer, sink));
    if let Err(e) = spawned {
        return (None, Err(format!("thread de capture : {e}")));
    }
    (Some(stream), Ok(describe(&device)))
}

fn build_input<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    tx: SyncSender<Vec<f32>>,
    controls: Arc<Controls>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let channels = config.channels.max(1) as usize;
    device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                let mono: Vec<f32> = data
                    .chunks(channels)
                    .map(|frame| {
                        frame.iter().map(|s| f32::from_sample(*s)).sum::<f32>() / channels as f32
                    })
                    .collect();
                // File pleine (thread d'encodage en retard) : on perd ce bloc.
                let _ = tx.try_send(mono);
            },
            move |e| {
                error!(error = %e, "erreur du flux d'entrée");
                controls.device_error.store(true, Ordering::Relaxed);
            },
            None,
        )
        .map_err(|e| e.to_string())
}

fn capture_worker(
    rx: Receiver<Vec<f32>>,
    device_rate: u32,
    controls: Arc<Controls>,
    mixer: Arc<Mutex<Mixer>>,
    sink: Arc<Mutex<Option<PacketSink>>>,
) {
    let mut encoder = match Encoder::new(controls.bitrate.load(Ordering::Relaxed)) {
        Ok(e) => e,
        Err(e) => {
            error!(error = %e, "encodeur Opus indisponible");
            return;
        }
    };
    let mut resampler = Resampler::new(device_rate, SAMPLE_RATE);
    let mut denoiser = Denoiser::new();
    let mut gate = VoiceGate::default();
    let mut pending: Vec<f32> = Vec::with_capacity(FRAME_SAMPLES * 4);
    let mut resampled = Vec::with_capacity(FRAME_SAMPLES * 2);
    let mut frame = vec![0.0f32; FRAME_SAMPLES];
    let mut seq: u16 = 0;
    let mut was_active = false;

    while let Ok(chunk) = rx.recv() {
        resampled.clear();
        resampler.process(&chunk, &mut resampled);
        pending.extend_from_slice(&resampled);

        while pending.len() >= FRAME_SAMPLES {
            frame.copy_from_slice(&pending[..FRAME_SAMPLES]);
            pending.drain(..FRAME_SAMPLES);

            let gain = controls.input_gain.load();
            if (gain - 1.0).abs() > f32::EPSILON {
                frame.iter_mut().for_each(|s| *s = (*s * gain).clamp(-1.0, 1.0));
            }
            if controls.noise_suppression.load(Ordering::Relaxed) {
                denoiser.process(&mut frame);
            }
            let level = level_db(&frame);
            controls.level_db.store(level);

            let blocked = !controls.loopback() && !controls.transmit_allowed.load(Ordering::Relaxed);
            let silenced = controls.muted() || controls.deafened() || blocked;
            let active = !silenced
                && match controls.mode() {
                    InputMode::VoiceActivity => gate.update(level, controls.vad_threshold_db.load()),
                    InputMode::PushToTalk => controls.ptt_pressed.load(Ordering::Relaxed),
                };
            controls.transmitting.store(active, Ordering::Relaxed);

            // On émet tant que la parole est active, plus une trame finale
            // marquée `end` pour que les autres arrêtent proprement la lecture.
            if active || was_active {
                let _ = encoder.set_bitrate(controls.bitrate.load(Ordering::Relaxed));
                match encoder.encode(&frame) {
                    Ok(payload) => {
                        let end = !active;
                        if controls.loopback() {
                            mixer.lock().push(VoiceDown {
                                sender: LOOPBACK_SESSION,
                                seq,
                                end,
                                payload,
                            });
                        } else if let Some(sink) = sink.lock().as_ref() {
                            sink(VoiceUp { seq, end, payload });
                        }
                        seq = seq.wrapping_add(1);
                    }
                    Err(e) => warn!(error = %e, "encodage impossible"),
                }
            }
            was_active = active;
        }
    }
    controls.transmitting.store(false, Ordering::Relaxed);
}

fn open_output(
    name: Option<&str>,
    controls: &Arc<Controls>,
    mixer: &Arc<Mutex<Mixer>>,
) -> (Option<cpal::Stream>, Result<String, String>) {
    let Some((device, _)) = find_output(name) else {
        return (None, Err("aucune sortie audio détectée".into()));
    };
    let supported = match device.default_output_config() {
        Ok(c) => c,
        Err(e) => return (None, Err(format!("{} : {e}", describe(&device)))),
    };
    let config = supported.config();
    let c = controls.clone();
    let m = mixer.clone();
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build_output::<f32>(&device, &config, m, c),
        SampleFormat::I16 => build_output::<i16>(&device, &config, m, c),
        SampleFormat::U16 => build_output::<u16>(&device, &config, m, c),
        SampleFormat::I32 => build_output::<i32>(&device, &config, m, c),
        other => Err(format!("format d'échantillon non pris en charge : {other}")),
    };
    match stream.and_then(|s| s.play().map(|_| s).map_err(|e| e.to_string())) {
        Ok(s) => (Some(s), Ok(describe(&device))),
        Err(e) => (None, Err(format!("{} : {e}", describe(&device)))),
    }
}

fn build_output<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mixer: Arc<Mutex<Mixer>>,
    controls: Arc<Controls>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
{
    let channels = config.channels.max(1) as usize;
    let mut resampler = Resampler::new(SAMPLE_RATE, config.sample_rate.0);
    let mut pending: VecDeque<f32> = VecDeque::with_capacity(FRAME_SAMPLES * 4);
    let mut frame = vec![0.0f32; FRAME_SAMPLES];
    let mut converted = Vec::with_capacity(FRAME_SAMPLES * 4);
    let err_controls = controls.clone();
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                let needed = data.len() / channels;
                while pending.len() < needed {
                    mixer.lock().mix(&mut frame);
                    let volume = if controls.deafened() {
                        0.0
                    } else {
                        controls.output_volume.load()
                    };
                    converted.clear();
                    resampler.process(&frame, &mut converted);
                    pending.extend(converted.iter().map(|s| soft_clip(s * volume)));
                }
                for out in data.chunks_mut(channels) {
                    let s = pending.pop_front().unwrap_or(0.0);
                    out.iter_mut().for_each(|o| *o = T::from_sample(s));
                }
            },
            move |e| {
                error!(error = %e, "erreur du flux de sortie");
                err_controls.device_error.store(true, Ordering::Relaxed);
            },
            None,
        )
        .map_err(|e| e.to_string())
}
