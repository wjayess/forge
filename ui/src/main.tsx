import { createRoot } from "react-dom/client";
import "./kit/kit.css";
import { App } from "./app/App";
import "./app/windows";
import { startBridge } from "./bridge";
import { startKeys } from "./kit/layers";

startKeys();
void startBridge().then(() => createRoot(document.getElementById("root")!).render(<App />));
