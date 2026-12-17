import { mount } from "svelte";
import App from "./App.svelte";
import { store } from "./lib/store.svelte";
import "./app.css";

store.init().catch((e) => console.error("initialisation", e));

export default mount(App, { target: document.getElementById("app")! });
