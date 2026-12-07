// The web layer: forge's whole interface, see-through over the world; only what's drawn here
// takes clicks. Until forge has its folders and database the start menu is up over all of it.

import { PromptHost, WindowHost } from "../kit/windows";
import { ToastHost } from "../kit/toasts";
import { TopBar } from "../shell/bar";
import { InfoCard } from "../shell/card";
import { ConflictPrompt } from "../shell/changes";
import { LoadingScreen } from "../shell/loading";
import { Minimap } from "../shell/minimap";
import { StartMenu } from "../shell/start";
import { StatusBar } from "../shell/status";
import { ToolHint } from "../shell/tool";

export function App() {
  return (
    <>
      <TopBar />
      <StatusBar />
      <InfoCard />
      <ToolHint />
      <Minimap />
      <ConflictPrompt />
      <StartMenu />
      <WindowHost />
      <PromptHost />
      <ToastHost />
      <LoadingScreen />
    </>
  );
}
