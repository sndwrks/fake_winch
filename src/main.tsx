import { getCurrentWindow } from "@tauri-apps/api/window";
import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App.tsx";
import { InspectorWindow } from "./components/InspectorWindow.tsx";
import "./index.css";

// Every window loads the same bundle; the Tauri window label picks the root.
const isInspector = getCurrentWindow().label === "inspector";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>{isInspector ? <InspectorWindow /> : <App />}</React.StrictMode>,
);
