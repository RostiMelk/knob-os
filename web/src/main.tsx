import "@astryxdesign/core/reset.css";
import "@astryxdesign/core/astryx.css";
import "./page.css";

import { Theme } from "@astryxdesign/core/theme";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";

import { App } from "./App";
import { settle } from "./settle";
import { knobTheme } from "./theme";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <Theme theme={knobTheme} mode="dark">
      <App />
    </Theme>
  </StrictMode>,
);
settle();
