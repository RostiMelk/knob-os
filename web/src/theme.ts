import { defineTheme } from "@astryxdesign/core/theme";
import { stoneTheme } from "@astryxdesign/theme-stone/built";

const SANS = {
  family: "Google Sans Flex Variable",
  fallbacks: '-apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif',
};

/** Gray, so the only color on the page is the knob, its screen and the app icons. */
export const knobTheme = defineTheme({
  name: "knob",
  extends: stoneTheme,
  // Not as tokens: the theme sets those again for touch screens.
  typography: { body: SANS, heading: SANS },
  tokens: {
    "--color-background-body": ["#ffffff", "#0c0c0d"],
    "--color-text-primary": ["#18181a", "#f5f5f6"],
    "--color-text-secondary": ["#66666b", "#a2a2a8"],
    "--color-accent": ["#18181a", "#f5f5f6"],
  },
  components: {
    // The off track has to stand out from the page on its own.
    switch: {
      base: { backgroundColor: "light-dark(#8e8e93, #636368)" },
      checked: { backgroundColor: "var(--color-accent)" },
    },
  },
});
