//! Énumération des périphériques audio.

use cpal::traits::{DeviceTrait, HostTrait};
use serde::Serialize;

#[derive(Debug, Clone, Default, Serialize)]
pub struct DeviceList {
    pub inputs: Vec<String>,
    pub outputs: Vec<String>,
    pub default_input: Option<String>,
    pub default_output: Option<String>,
}

pub fn list_devices() -> DeviceList {
    let host = cpal::default_host();
    fn names(devices: impl Iterator<Item = cpal::Device>) -> Vec<String> {
        let mut v: Vec<String> = devices.filter_map(|d| d.name().ok()).collect();
        v.dedup();
        v
    }
    DeviceList {
        inputs: host.input_devices().map(names).unwrap_or_default(),
        outputs: host.output_devices().map(names).unwrap_or_default(),
        default_input: host.default_input_device().and_then(|d| d.name().ok()),
        default_output: host.default_output_device().and_then(|d| d.name().ok()),
    }
}

/// Périphérique d'entrée par nom, ou celui par défaut si `name` est vide ou introuvable.
pub(crate) fn find_input(name: Option<&str>) -> Option<(cpal::Device, bool)> {
    let host = cpal::default_host();
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        if let Some(d) = host
            .input_devices()
            .ok()
            .and_then(|mut it| it.find(|d| d.name().ok().as_deref() == Some(name)))
        {
            return Some((d, true));
        }
    }
    host.default_input_device().map(|d| (d, name.is_none_or(str::is_empty)))
}

pub(crate) fn find_output(name: Option<&str>) -> Option<(cpal::Device, bool)> {
    let host = cpal::default_host();
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        if let Some(d) = host
            .output_devices()
            .ok()
            .and_then(|mut it| it.find(|d| d.name().ok().as_deref() == Some(name)))
        {
            return Some((d, true));
        }
    }
    host.default_output_device().map(|d| (d, name.is_none_or(str::is_empty)))
}
