# Corvo 0.7.3

Switch Windows, faster rendering and search, and macOS and Windows releases.

## Switch Windows

- Type `switch` to list the open windows in front-to-back order. Enter brings the chosen window to the front.
- Add words after `switch` to filter by app name or window title. Add `sort:oldest` to run the list back to front.
- The launcher shows window titles when macOS grants Accessibility access.

## Rendering and async

- The result list renders only visible rows, so typing and scrolling stay fast with long lists.
- A new keystroke cancels the stale search. Command searches and slow file reads run off the UI thread.
- Calculator history opens on the live panel. The panel no longer closes before the page appears.
- On Linux X11, the launcher takes input focus when it opens, so keyboard shortcuts work with more window managers.

## Releases

- macOS and Linux builds and release assets remain active. Windows builds and release assets stay disabled.

# Corvo 0.7.2

The version Corvo reports is now the real one, and calculator history has its own page.

## Updates

- About and the update check now read the release version from the app manifest instead of a stale crate version. Before this, a freshly updated app still displayed 0.6.0 and kept offering the same update.

## Calculator

- The calculator history opens as its own page, like clipboard history. It lists every stored evaluation with how long ago it was made, filters as you type, and lets you copy a result with Enter or paste it into the previous app with Cmd+Enter.
- The built-in Calculator History command opens that page directly.
- An empty page says there are no calculations yet, and clearing history refreshes the page.

# Corvo 0.7.1

Calculator fixes that landed after 0.7.0.

## Calculator

- A bare expression such as `10/2` now answers while typing, without the `calculator` keyword.
- Ordinary searches no longer return calculator history rows. History appears only in the scoped `calculator` search.
- History saves an evaluation when the user commits it, so typing `123` no longer stores `1`, `12` and `123`.
- The shared history tests are serialized, so they stop racing under parallel test execution.
