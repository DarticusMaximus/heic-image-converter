import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { DEFAULT_SETTINGS, bootstrapSettings } from "./settings";
import "./styles.css";

async function start() {
  let initialSettings = DEFAULT_SETTINGS;
  let settingsLoadFailed = false;
  try {
    const bootstrap = await bootstrapSettings();
    initialSettings = bootstrap.settings;
    settingsLoadFailed = bootstrap.loadFailed;
  } catch {
    // bootstrap never rejects; this is belt and braces
  }
  ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
    <React.StrictMode>
      <App initialSettings={initialSettings} settingsLoadFailed={settingsLoadFailed} />
    </React.StrictMode>,
  );
}
void start();
