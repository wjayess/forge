import { createRoot } from "react-dom/client";
import "./kit/kit.css";
import { App } from "./app/App";
import "./app/windows";
import { startBridge } from "./bridge";
import { loadGameFont } from "./kit/gamefont";
import { startKeys } from "./kit/keyboard";

startKeys();
loadGameFont();
void startBridge().then(() => createRoot(document.getElementById("root")!).render(<App />));
