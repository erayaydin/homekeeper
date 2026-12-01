import { mount } from "svelte";

import "./app.css";
import "./themes.css";
import App from "./App.svelte";

if (!import.meta.env.DEV) {
  document.addEventListener("contextmenu", (event) => event.preventDefault());
}

const target = document.getElementById("app");
if (!target) {
  throw new Error("index.html has no #app element");
}

export default mount(App, { target });
