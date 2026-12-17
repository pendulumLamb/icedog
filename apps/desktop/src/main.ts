import { createApp } from "vue";
import { createPinia } from "pinia";
import App from "./App.vue";
import "./style.css";
import "vue-sonner/style.css";
import { initSettings } from "@/lib/settings";

initSettings();

createApp(App).use(createPinia()).mount("#app");
