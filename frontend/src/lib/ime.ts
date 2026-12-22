import type { KeyboardEvent } from "react";

/**
 * Whether a key press belongs to an input method's composition. WebKit (the
 * desktop app's webview on macOS) ends the composition before it reports the
 * Enter that accepted it, so `isComposing` is already false for that key; it
 * still carries key code 229 (https://bugs.webkit.org/show_bug.cgi?id=165004).
 */
export function isComposingKey(e: KeyboardEvent): boolean {
  return e.nativeEvent.isComposing || e.keyCode === 229;
}
