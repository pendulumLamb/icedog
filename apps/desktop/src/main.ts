import { createApp } from "vue";
import { createPinia } from "pinia";
import App from "./App.vue";
import TrayPanel from "./components/TrayPanel.vue";
import "./style.css";
import "vue-sonner/style.css";
import { initSettings } from "@/lib/settings";
import { initPlatform } from "@/lib/platform";

const isTrayWindow = new URLSearchParams(window.location.search).get("view") === "tray";
if (isTrayWindow) document.documentElement.classList.add("tray-window");

initSettings();

void initPlatform().then(() => {
  createApp(isTrayWindow ? TrayPanel : App)
    .use(createPinia())
    .mount("#app");
});
