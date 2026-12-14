# Behaviour inventory (UI parity)

One row per interaction on the site (`legacy-web` at `eb2aa6b`). Each row
names the desktop test that covers it once it is ported: an `AppState`
reducer test where possible, otherwise an injected-event test.

- **web source** is a path under `frontend/` at `eb2aa6b` (read it with
  `git show eb2aa6b:frontend/<path>`); `tests/<file> › <name>` is the vitest
  test that pins the behaviour on the site.
- **status** is `todo` (not yet covered on the desktop), `covered` (the
  desktop test passes), or `web-only` (no desktop counterpart, with the
  reason).
- Two modules are on the site but never mounted at `eb2aa6b`: `App.tsx`
  passes `paletteOpen: false` and renders no `CommandPalette`, and nothing
  calls `settings.load`/`apply`. Their rows describe the component's own
  behaviour (and its vitest tests), which the desktop's palette must match;
  there is no screenshot reference for them (no palette case in
  `cases.json`).

## Keymap (`src/shortcuts/keymap.ts`, `useShortcuts.ts`)

| behaviour | web source | desktop test | status |
|---|---|---|---|
| Ctrl/Cmd+Enter visualizes in edit mode, also from inside the editor | `shortcuts/keymap.ts` resolveShortcut; `tests/keymap.test.ts › resolves with ctrl or meta in edit mode, even inside the editor`; `tests/App.test.tsx › Ctrl+Enter visualizes from edit mode` | — | todo |
| Ctrl/Cmd+Enter is inert: plain Enter, both Ctrl and Cmd, extra modifiers, key repeat, trace mode, while loading | `tests/keymap.test.ts › does not resolve: plain Enter, both mods, extra mods, repeat, trace mode, loading` | — | todo |
| ← / → step back / forward in trace mode | `shortcuts/keymap.ts`; `tests/keymap.test.ts › resolves arrows and Home/End in trace mode`; `tests/App.test.tsx › arrows step, End/Home jump, Escape stops` | — | todo |
| Holding ← / → repeats (scrub); Home/End/T do not repeat | `tests/keymap.test.ts › allows key repeat for prev/next only`, `› t does not repeat on hold` | — | todo |
| Home / End jump to the first / last step | `shortcuts/keymap.ts`; `tests/App.test.tsx › arrows step, End/Home jump, Escape stops` | — | todo |
| → follows breakpoints like the Next button (next hit, else one step) | `App.tsx` registerStepHandlers `next` | — | todo |
| Stepping keys need exact modifiers (none) | `tests/keymap.test.ts › requires exact modifiers` | — | todo |
| Stepping keys are inert in edit mode | `tests/keymap.test.ts › does not resolve in edit mode`; `tests/App.test.tsx › stepping keys are inert in edit mode` | — | todo |
| Stepping keys are inert while focus is editable (input, textarea, select, contenteditable, inside the editor) | `shortcuts/useShortcuts.ts` isEditableTarget; `tests/keymap.test.ts › does not resolve when focus is editable`; `tests/useShortcuts.test.tsx › ignores stepping keys when focus is in an input`, `› true for input, textarea, select, contenteditable, and inside .cm-editor`, `› false for buttons, plain divs, and non-elements` | — | todo |
| A key another handler already consumed (editor autocomplete, fold) resolves to nothing | `tests/keymap.test.ts › never resolves an event something else already handled` | — | todo |
| Unbound keys pass through untouched (no preventDefault) | `tests/keymap.test.ts › ignores unbound keys`; `tests/useShortcuts.test.tsx › leaves unresolved keys untouched (no preventDefault)`, `› does not preventDefault when the action has no handler` | — | todo |
| A resolved shortcut prevents the key's default | `tests/useShortcuts.test.tsx › dispatches the resolved action and prevents default` | — | todo |
| Esc stops the trace (back to the editor), even from an editable focus | `shortcuts/keymap.ts`; `tests/keymap.test.ts › stops the trace otherwise, even from editable focus`, `› still stops the trace on Escape when no popup is open` | — | todo |
| Esc closes the open popup first, in order: palette, help, heap tree; only then stops | `tests/keymap.test.ts › Esc closes the palette ahead of help/heap/stop`, `› closes help first, in any mode`, `› help close takes precedence over heap close`, `› closes the heap popup when heapOpen and help is closed` | — | todo |
| Esc is inert in edit mode with nothing open, with modifiers, or on repeat | `tests/keymap.test.ts › does not resolve: edit mode without help, modifiers, repeat` | — | todo |
| ? toggles the help overlay in both modes, with or without Shift | `tests/keymap.test.ts › resolves with or without shift, in both modes`; `tests/App.test.tsx › has no topbar help button; ? key toggles the overlay in edit mode` | — | todo |
| ? is inert while typing, with Ctrl/Cmd/Alt, or on repeat | `tests/keymap.test.ts › does not resolve when typing, with ctrl/meta/alt, or on repeat` | — | todo |
| Esc closes help without stopping the trace | `tests/App.test.tsx › ? opens help; Escape closes it without stopping the trace` | — | todo |
| T toggles Memory / Call Tree in trace mode | `shortcuts/keymap.ts`; `tests/keymap.test.ts › t in trace mode toggles the tree tab` | — | todo |
| T is inert in edit mode, in editables and with modifiers | `tests/keymap.test.ts › t is inert in edit mode, in editables, and with modifiers` | — | todo |
| Cmd+K or Ctrl+Shift+K toggles the command palette, also while typing; plain Ctrl+K is left to the editor | `shortcuts/keymap.ts`; `tests/keymap.test.ts › opens on Cmd+K`, `› opens on Ctrl+Shift+K`, `› opens even while focus is editable`, `› plain Ctrl+K (no shift) does not open — leaves it for the editor` (the action has no handler at `eb2aa6b`) | — | todo |
| The help overlay lists every binding in SHORTCUT_TABLE (one source of truth) | `shortcuts/HelpOverlay.tsx`; `tests/keymap.test.ts › appears in the shortcut table`, `› documents every binding`; `tests/HelpOverlay.test.tsx › is a dialog listing every binding from SHORTCUT_TABLE` | — | todo |
| One window key listener reads the latest context and is removed on unmount | `tests/useShortcuts.test.tsx › reads the latest context without re-binding the listener`, `› removes the listener on unmount` | — | todo |

## Command palette (`src/palette/commands.ts`, `CommandPalette.tsx`, `usePalette.ts`; not mounted)

| behaviour | web source | desktop test | status |
|---|---|---|---|
| Command "Visualize execution" (hint Ctrl+↵), edit mode only | `palette/commands.ts` id `visualize`; `tests/commands.test.ts › offers Visualize in edit mode and Next in trace mode only` | — | todo |
| Command "Stop trace" (hint Esc), trace mode only | `palette/commands.ts` id `stop` | — | todo |
| Command "Clear all breakpoints" (keyword remove), trace mode only | `palette/commands.ts` id `clear-bp` | — | todo |
| Command "Paste over editor" (keywords clipboard replace), edit mode only; replaces the document in one undoable step | `palette/commands.ts` id `paste`; `CodePanel.tsx` editorApiRef.replaceAll; `tests/CodePanel.test.tsx › replaces the whole document, fires onChange, and is undoable in one step` | — | todo |
| Command "Next step" (hint →), trace mode only | `palette/commands.ts` id `next` | — | todo |
| Command "Previous step" (hint ←), trace mode only | `palette/commands.ts` id `prev` | — | todo |
| Command "First step" (hint Home), trace mode only | `palette/commands.ts` id `first` | — | todo |
| Command "Last step" (hint End), trace mode only | `palette/commands.ts` id `last` | — | todo |
| Command "Toggle Memory / Call Tree" (hint T, keywords graph calltree), trace mode only | `palette/commands.ts` id `toggle-tree` | — | todo |
| Commands "Font size: Small / Medium / Large", the active one checked | `palette/commands.ts` ids `font-S`, `font-M`, `font-L`; `tests/commands.test.ts › marks the active font-size value with a check hint`; `tests/CommandPalette.test.tsx › marks the active setting value with a check` | — | todo |
| Commands "Line numbers: Relative / Absolute", the active one checked | `palette/commands.ts` ids `ln-rel`, `ln-abs` | — | todo |
| Commands "Paste button: Shown / Hidden", the active one checked | `palette/commands.ts` ids `pb-show`, `pb-hide` | — | todo |
| Command "Toggle keyboard help" (hint ?, keyword shortcuts) | `palette/commands.ts` id `help` | — | todo |
| A numeric query ("5" or "step 5") adds "Jump to step N" first, trace mode only | `palette/commands.ts` buildCommands; `tests/commands.test.ts › adds a jump-to-step command in trace mode for a numeric query`, `› does not add jump-to-step in edit mode` | — | todo |
| Commands whose `when` fails for the mode are hidden | `tests/commands.test.ts › drops commands whose when() is false for the mode` | — | todo |
| Fuzzy subsequence match, case-insensitive; contiguity, then earlier match, then shorter title rank first | `palette/commands.ts` fuzzyScore, rank; `tests/commands.test.ts › returns null when not a subsequence`, `› matches subsequence out of order-adjacency`, `› is case-insensitive`, `› scores a contiguous match higher than a scattered one`, `› scores an earlier match higher than a later one for equal contiguity`, `› returns 0 for an empty query`, `› keeps only matches, best first` | — | todo |
| Empty query: recent commands first (most recent first), then the rest in declared order, under group headers (Navigation, Actions, View, Settings, Help) | `palette/commands.ts` emptyOrder; `palette/CommandPalette.tsx` GROUP_ORDER; `tests/commands.test.ts › puts existing recent ids first in recent order, rest in declared order`; `tests/CommandPalette.test.tsx › shows group headers on empty query` | — | todo |
| Typing filters to a flat ranked list without headers; the selection resets to the first row | `tests/CommandPalette.test.tsx › filters to a flat list (no headers) when typing` | — | todo |
| ↑ / ↓ move the selection, wrapping; hovering a row selects it | `palette/CommandPalette.tsx` onKeyDown, onMouseEnter | — | todo |
| Enter or a click runs the selected command, records it as recent and closes | `tests/CommandPalette.test.tsx › runs the selected command on Enter and reports its id`; `settings/settings.ts` pushRecent | — | todo |
| Esc or a click on the backdrop closes the palette | `tests/CommandPalette.test.tsx › closes on Escape`; `palette/CommandPalette.tsx` backdrop onMouseDown | — | todo |
| Closing restores focus to what had it before | `palette/usePalette.ts`; `tests/usePalette.test.tsx › toggles open state`, `› close() sets open to false`, `› restores focus to the previously focused element on close` | — | todo |
| No matches shows the empty state | `palette/CommandPalette.tsx`; `index.css` `.empty-state` comment | — | todo |

## Settings (`src/settings/settings.ts`; not mounted)

| behaviour | web source | desktop test | status |
|---|---|---|---|
| Font size S/M/L: stored but never applied on the site (`apply` sets `--data-font-size`, which `index.css` never reads), so no `@S`/`@L` reference cases exist; Task 9 adds a desktop scaling test | `settings/settings.ts` apply, FONT_PX; `tests/settings.test.ts › sets the font-size CSS var` | — | web-only (dead code on the site) |
| Line numbers: relative (vim-style, the current line absolute) by default; absolute is a stock gutter | `CodePanel.tsx` relativeLineNumbers, lineNumberMode; `tests/CodePanel.test.tsx › shows a relative gutter by default`, `› switches to a stock line-number gutter in absolute mode` | — | todo |
| The relative gutter's current line is the cursor line in edit mode and the just-executed (else next) line in trace mode | `CodePanel.tsx` relativeLineNumbers | — | todo |
| Paste button shown/hidden setting (no paste button is rendered at `eb2aa6b`) | `settings/settings.ts` showPasteButton | — | todo |
| Settings persist across launches; partial or legacy data merges over the defaults; corrupt data gives the defaults | `settings/settings.ts` load, save; `tests/settings.test.ts › returns defaults when storage is empty`, `› merges partial/legacy JSON over defaults`, `› returns defaults on corrupt JSON`, `› round-trips through save` | — | todo |
| Recent palette commands: newest first, deduped, capped at 5 | `settings/settings.ts` pushRecent; `tests/settings.test.ts › moves id to front, dedupes, caps at 5` | — | todo |

## Player and breakpoints (`src/player/*`, `controls/Vcr.tsx`, `CodePanel.tsx`)

| behaviour | web source | desktop test | status |
|---|---|---|---|
| Next / Prev / First / Last step, clamped at both ends | `player/usePlayer.ts`; `tests/usePlayer.test.ts › steps and clamps at bounds`; `tests/Vcr.test.tsx › shows counter and advances on Next` | — | todo |
| First/Prev disabled on the first step, Next/Last on the last | `controls/Vcr.tsx` | — | todo |
| The counter reads "Step N of M" | `controls/Vcr.tsx`; `tests/Vcr.test.tsx › shows counter and advances on Next` | — | todo |
| Dragging the slider scrubs to that step | `controls/Vcr.tsx`; `tests/Vcr.test.tsx › scrubs to a step with the slider` | — | todo |
| One step mark per step on the slider, none past 60 steps | `controls/Vcr.tsx` STEP_MARK_LIMIT; `tests/Vcr.test.tsx › renders a step mark per step`, `› omits step marks when the trace is too dense` | — | todo |
| Marks and ticks sit on the thumb's travel range, not the raw track | `controls/Vcr.tsx` markLeft; `tests/Vcr.test.tsx › positions breakpoint ticks on the thumb travel range` | — | todo |
| The previous and next lines are known around the current step (green just-executed and red next arrows) | `player/usePlayer.ts`; `tests/usePlayer.test.ts › exposes prevLine and nextLine around the current step`, `› exposes prevPoint (null at the first step)`; `tests/CodePanel.test.tsx › renders a green marker on just-executed line and red on next line` | — | todo |
| The just-executed line is tinted, not the next line | `tests/CodePanel.test.tsx › highlights the just-executed line instead of the next line` | — | todo |
| Clicking a code line (or its gutter) in trace mode toggles a breakpoint there | `CodePanel.tsx` execGutter, domEventHandlers; `player/breakpoints.ts`; `tests/CodePanel.test.tsx › toggles a breakpoint on gutter click in trace mode (readOnly)`; `tests/breakpoints.test.ts › adds a line that is absent`, `› removes a line that is present`, `› does not mutate the input set` | — | todo |
| Clicks in edit mode place the cursor and never toggle breakpoints | `tests/CodePanel.test.tsx › does not toggle breakpoints on gutter click in edit mode` | — | todo |
| A breakpoint line gets a red bar on its left edge | `index.css` `.cm-line.cm-bp` | — | todo |
| A breakpoint on a line the trace never reaches is dead: grey bar, dimmed line | `player/breakpoints.ts` deadBreakpointLines; `tests/CodePanel.test.tsx › styles a never-reached breakpoint line as dead instead of active`; `tests/breakpoints.test.ts › returns breakpoint lines the trace never visits, sorted`, `› returns empty when every breakpoint is visited`, `› returns empty when there are no breakpoints` | — | todo |
| Dead breakpoints are named in a notice under the slider (singular and plural wording) | `controls/Vcr.tsx` deadLinesMsg; `tests/Vcr.test.tsx › warns about breakpoints on lines the trace never reaches`, `› shows no dead-breakpoint warning when all breakpoints are hit` | — | todo |
| One red tick on the slider per step that hits a breakpoint | `player/usePlayer.ts` hitSteps; `tests/usePlayer.test.ts › hitSteps returns indices whose line is a breakpoint`; `tests/Vcr.test.tsx › renders a tick per breakpoint hit` | — | todo |
| With breakpoints set, Next jumps to the next hit, or single-steps when none is ahead | `player/usePlayer.ts` nextHit; `tests/usePlayer.test.ts › nextHit jumps to the next step on a breakpoint line`, `› nextHit single-steps when no breakpoint hit remains ahead`; `tests/Vcr.test.tsx › Next jumps to the next breakpoint hit when breakpoints are set` | — | todo |
| "Clear breakpoints" appears only while there are breakpoints and clears them all | `controls/Vcr.tsx`; `tests/Vcr.test.tsx › clears all breakpoints with one click`, `› hides the clear button when there are no breakpoints` | — | todo |
| Breakpoints survive Stop and a new Visualize | `App.tsx` breakpoints state lives above the Workspace | — | todo |
| The Visualize button counts whole seconds while tracing ("Visualizing… Ns"), restarting at 0 each run | `player/useElapsed.ts`; `App.tsx`; `tests/useElapsed.test.ts › starts at 0 when inactive`, `› counts up in seconds while active`, `› resets to 0 on a new active edge` | — | todo |

## Shell, editor and panes (`App.tsx`, `CodePanel.tsx`, `Divider.tsx`, `divider.ts`)

| behaviour | web source | desktop test | status |
|---|---|---|---|
| Starts in edit mode: Visualize shown, Stop absent, the empty state on the right | `App.tsx`; `tests/App.test.tsx › starts in editing state: Visualize shown, Stop absent` | — | todo |
| Visualize traces the editor's code; Stop replaces it | `App.tsx` visualize; `tests/App.test.tsx › shows Stop and hides Visualize after a successful visualize` | — | todo |
| While tracing, the hint "Tracing can take up to ~45s…" shows and Visualize is disabled | `App.tsx` trace-hint | — | todo |
| Stop returns to the editor with the same code, clearing the error and the heap popup | `App.tsx` stop | — | todo |
| The editor is editable in edit mode and locked in trace mode | `CodePanel.tsx` modeExtensions; `tests/CodePanel.test.tsx › is editable when readOnly is false`, `› is locked when readOnly is true`, `› switches to locked when readOnly changes to true` | — | todo |
| The cursor line is highlighted in edit mode only, never stuck in trace mode | `tests/CodePanel.test.tsx › highlights the cursor line in edit mode`, `› does not paint a stuck cursor line in trace mode`, `› drops the highlight when switching into trace mode` | — | todo |
| Undo/redo history in the editor | `CodePanel.tsx` history; `tests/CodePanel.test.tsx › supports undo via history` | — | todo |
| Fold gutter: fold markers on foldable lines, click to fold | `CodePanel.tsx` foldGutter; `tests/CodePanel.test.tsx › renders a fold gutter` | — | todo |
| Autocomplete: C++ keywords and common std names, plus words already in the document | `CodePanel.tsx` CPP_WORDS, docWordCompletions | — | todo |
| Auto-closing brackets, bracket matching, auto-indent on input, two-space indent, Tab indents | `CodePanel.tsx` closeBrackets, bracketMatching, indentOnInput, indentUnit, indentWithTab | — | todo |
| C++ syntax colours: keywords, types, numbers, strings, comments, preprocessor | `CodePanel.tsx` cppHighlight | — | todo |
| A compile error shows the error banner, marks its line with a cross and a red tint | `App.tsx` err/errLine; `tests/App.test.tsx › highlights the compile-error line in the editor`; `tests/CodePanel.test.tsx › highlights the error line and places a gutter marker`, `› shows no error styling when errorLine is null` | — | todo |
| The error mark clears on the next Visualize | `tests/App.test.tsx › clears the error highlight on the next visualize`; `tests/CodePanel.test.tsx › clears the highlight when errorLine becomes null` | — | todo |
| Dragging the main divider resizes code/right panes, clamped to 20–80 % | `Divider.tsx`; `divider.ts` splitFromPointer; `tests/divider.test.ts › returns 50 at the midpoint`, `› maps an interior point to its percentage`, `› clamps to 20 at or under the left edge`, `› clamps to 80 at or over the right edge`, `› accounts for rect.left offset`, `› returns 50 when the rect has zero width` | — | todo |
| Double-clicking a divider resets it (to 50 %, or its own default) | `Divider.tsx`; `tests/Divider.test.tsx › resets to 50 on double click by default`, `› resets to a custom defaultPct on double click`, `› calls onReset instead of onResize on double click when provided` | — | todo |
| Stdout pane grows with its output until the stdout divider is dragged (8–60 %); double-click returns to auto | `App.tsx` stdoutSplit; `tests/App.test.tsx › stdout pane auto-sizes with content until dragged, and reset returns to auto`; `tests/Divider.test.tsx › renders horizontal orientation with the divider-h class`, `› resizes from clientY when horizontal`; `tests/divider.test.ts › maps a vertical pointer with the y axis`, `› clamps to custom bounds` | — | todo |
| Stack/heap divider drags the split inside the memory panel | `viz/MemoryView.tsx`; `tests/MemoryView.test.tsx › renders a draggable divider between the stack and heap panes`, `› updates the stack/heap split while dragging the divider` | — | todo |
| Stdout shows the program's output up to the current step | `App.tsx` stdout-bar | — | todo |
| Help overlay closes from its × and from the backdrop, not from a click on the panel | `shortcuts/HelpOverlay.tsx`; `tests/HelpOverlay.test.tsx › calls onClose from the close button and the backdrop, not the panel` | — | todo |
| No help button in the top bar (? only) | `tests/App.test.tsx › has no topbar help button; ? key toggles the overlay in edit mode` | — | todo |

## Tabs and the call tree / log (`App.tsx`, `viz/CallTreePanel.tsx`, `CallLogPanel.tsx`, `NodeDetail.tsx`)

| behaviour | web source | desktop test | status |
|---|---|---|---|
| After Visualize the tabs are Memory and Call Tree, Memory selected | `tests/App.test.tsx › shows Memory and Call Tree tabs after visualize, Memory selected` | — | todo |
| Clicking a tab switches the panel | `tests/App.test.tsx › switching to the Call Tree tab swaps the panel` | — | todo |
| A recursive trace marks Call Tree with a yellow dot until it is first opened | `tests/App.test.tsx › marks the Call Tree tab with a dot on recursive traces, cleared on first visit`, `› shows no dot for non-recursive traces` | — | todo |
| A Graph tab appears only for graph-shaped programs (graph code, pointer tree, list, trie), never for a 2-D DP table | `App.tsx` graphAvailable; `tests/graph/AppGraph.test.tsx` (all six) | — | todo |
| tree / log sub-tabs switch within Call Tree | `tests/App.test.tsx › toggles between call tree and call log within the Call Tree tab` | — | todo |
| Call tree draws the whole run; not-yet-called nodes and their edges are ghosts; states current, on-stack, returned | `viz/CallTreePanel.tsx`; `tests/CallTreePanel.test.tsx › renders the whole tree; not-yet-called nodes are future ghosts`, `› tags nodes with their state classes`, `› draws every edge; edges to future nodes are ghosted` | — | todo |
| Node labels show the arguments, and "→ value" once returned; labels over 32 chars are cut with … | `tests/CallTreePanel.test.tsx › labels args and marks returned calls with → ?`; `CallTreePanel.tsx` trimLabel | — | todo |
| Each node box fits its final label, square corners | `tests/CallTreePanel.test.tsx › sizes each box to its (final) label and squares the corners` | — | todo |
| Dragging the background pans; the wheel zooms about the pointer; + / − zoom about the centre; scale is clamped | `viz/treeCamera.ts`; `tests/CallTreePanel.test.tsx › dragging the background pans the canvas`, `› wheel zooms`; `tests/treeCamera.test.ts › dragging right moves the world right (camera left)`, `› respects scale: screen pixels convert to world units`, `› keeps the world point under the anchor fixed`, `› clamps scale to [MIN_SCALE, MAX_SCALE]` | — | todo |
| Stepping keeps the current call in view with a minimal pan, never fighting a manual pan otherwise | `CallTreePanel.tsx` followIfOffscreen; `tests/treeCamera.test.ts › returns the same camera when the rect is visible`, `› pans minimally to reveal a rect off the right edge`, `› pans minimally to reveal a rect above the top edge` | — | todo |
| Clicking a node opens its detail (signature, args, returns, frame, called/returned steps) and never moves the step | `viz/NodeDetail.tsx`; `tests/CallTreePanel.test.tsx › clicking a node opens the detail panel — signature, args, return, address, steps` | — | todo |
| A live call's detail says "not returned yet" | `tests/CallTreePanel.test.tsx › says 'not returned yet' for a live invocation` | — | todo |
| A selection preview-lights every future node called up to it | `tests/CallTreePanel.test.tsx › selection preview-lights every node called up to the selected one` | — | todo |
| Esc, the ×, and a background click deselect; the selection survives stepping | `tests/CallTreePanel.test.tsx › Esc, close button, and background click all deselect`; `tests/dismissal.test.tsx › closes the node detail with the × button`, `› closes the node detail with Escape`, `› gives its close button an accessible name` | — | todo |
| Clicking an argument row expands its decoded value with its step; pointers auto-deref; several stay pinned and collapse independently | `NodeDetail.tsx` VarRow; `tests/CallTreePanel.test.tsx › clicking a variable row expands its decoded cell with the step number`, `› auto-derefs a pointer variable to its target value`, `› pins multiple expansions and collapses each independently`, `› expansion cells carry no data-port-id` | — | todo |
| Expansions reset when another node is selected; returns/frame rows do not expand | `tests/CallTreePanel.test.tsx › clears expansions when a different node is selected`, `› switching selection directly from one node to another (no close in between) starts the new node's vars collapsed`, `› non-variable rows (returns, frame) are not expandable` | — | todo |
| Call log lists every call indented by depth, with state classes and future ghosts | `viz/CallLogPanel.tsx`; `tests/CallLogPanel.test.tsx › indents each row by its depth and lists the whole trace`, `› tags rows with their nodeState class; future rows are ghosts`, `› marks a fully-returned row with cl-returned` | — | todo |
| A returned row shows its return value | `tests/CallLogPanel.test.tsx › shows the return value on a returned row` | — | todo |
| A subtree that returned before the current step folds itself; ▶/▼ toggles a fold and shows "(N calls)" | `viz/callLog.ts`; `tests/CallLogPanel.test.tsx › clicking a fold triangle collapses the subtree and shows a count`, `› auto-folds a subtree that returned before the current step, hiding its children` | — | todo |
| Clicking a row, or Enter/Space on it, opens its detail without moving the step; Esc deselects | `tests/CallLogPanel.test.tsx › clicking a row opens NodeDetail and never changes the step`, `› opens NodeDetail when a row is activated by keyboard (Enter), never moving the step`, `› switching selection directly from one row to another (no close in between) starts the new node's vars collapsed` | — | todo |
| The log scrolls the current call into view on each step | `CallLogPanel.tsx` scrollIntoView | — | todo |

## Memory panel (`viz/MemoryView.tsx`, `MemoryCell.tsx`, `Connectors.tsx`)

| behaviour | web source | desktop test | status |
|---|---|---|---|
| Globals, stack frames by function name (current frame marked) and heap sections | `tests/MemoryView.test.tsx › renders globals, stack frames by name, and heap sections`, `› renders a stack pane and a heap pane side by side` | — | todo |
| A changed value tints its cell (only the changed child of a container; a container's own summary tints its header only) | `viz/memoryDiff.ts`; `tests/App.test.tsx › tints a cell after stepping to a point where its value changed`; `tests/MemoryView.test.tsx › tints cells whose value changed since the previous point`, `› tints nothing when there is no previous point`, `› does not tint a composite container body when the container id is marked changed`; `tests/bento.render.test.tsx › marks a changed leaf tile with cell-changed` | — | todo |
| Compiler internals hide behind a per-frame "▸ N internals" toggle, collapsed by default | `MemoryView.tsx` FrameView; `tests/MemoryView.test.tsx › hides compiler internals behind a per-frame toggle, collapsed by default`, `› renders no internals toggle when a frame has none` | — | todo |
| Containers past 8 children collapse behind "… N more", which expands on click | `MemoryCell.tsx` COLLAPSE_AT | — | todo |
| A long string's characters stay behind "show N chars"; a short one shows its glyphs; changed characters auto-show | `tests/MemoryView.test.tsx › shows a short std::string's characters as a glyph run under the quoted value`, `› keeps a long std::string's characters collapsed behind the quoted value`, `› auto-shows changed std::string characters`; `tests/charViewToggle.render.test.ts › keeps a long string behind the collapse chip` | — | todo |
| "⇄ chars" / "⇄ string" flips a string (or a whole vector of strings at once) between glyphs and an indexed char array | `viz/charView.ts`; `tests/charViewToggle.render.test.ts` (all nine) | — | todo |
| Struct-like values render as bento tiles (not vectors); tiles keep their ids for connectors | `tests/bento.render.test.tsx › renders a .bento container for a struct-like cell`, `› nests a .bento compartment for a nested pair child`, `› does NOT render .bento for a vector`, `› keeps data-cell-id on bento tiles so connectors resolve` | — | todo |
| 2-D containers render as matrices, 3-D as indexed slices, 4-D+ as linear nesting; maps as key/value rows | `tests/MemoryView.test.tsx › renders a rectangular 2D container as aligned matrix rows`, `› renders a 3D container as an indexed list of 2D matrix slices`, `› renders 4D and deeper containers as indexed linear nesting`, `› renders recovered unordered_multimap rows with key/value layout`, `› renders a placeholder map as a grid, not key/value pairs` | — | todo |
| Pointer arrows from each reference's port to its target; unresolved ones dashed red; arrows redraw on step, resize and scroll | `viz/Connectors.tsx`; `tests/Connectors.test.tsx › draws one path per resolved link with container-relative coordinates`, `› skips links whose endpoints are missing` | — | todo |
| Clicking an arrow selects it and highlights both ends; a click elsewhere in memory, or a step, clears it | `MemoryView.tsx` selected; `tests/Connectors.test.tsx › calls onSelect with the link when a connector is clicked` | — | todo |
| Arrows from a dimmed (out-of-scope) source are drawn inactive unless selected | `tests/Connectors.test.tsx › marks a dimmed-source link inactive, but not when it is selected` | — | todo |
| A priority_queue shows a min/max-heap badge and a "⇄ tree" chip that opens the heap-tree popup | `MemoryCell.tsx`; `tests/stl/HeapTreePanel.test.tsx › shows a min-heap badge for a greater<> comparator`, `› shows a '⇄ tree' button that fires onHeapOpen with the cell id`, `› has no ⇄ array button and never inlines a tree body`, `› omits the tree button when no onHeapOpen is provided`; `tests/MemoryView.test.tsx › clicking ⇄ tree calls onHeapOpen with the pq cell id` | — | todo |
| Heap-tree popup: docked bottom-right, no backdrop, name + badge + "step N", one node per element with edges, root marked; keeps stepping while open | `viz/stl/HeapTreeOverlay.tsx`, `HeapTreePanel.tsx`; `tests/stl/HeapTreeOverlay.test.tsx` (all four); `tests/stl/HeapTreePanel.test.tsx › renders one node per child and one edge per non-root`, `› marks the root node as the top`, `› renders nothing but an empty frame for an empty heap`, `› renders composite (pair) payload nodes with their edges`; `tests/MemoryView.test.tsx › renders no overlay when activeHeapCell is null`, `› renders the overlay when activeHeapCell resolves to the pq` | — | todo |
| The heap-tree popup closes on ×, Esc, Stop, a new Visualize, or when its queue leaves memory | `App.tsx` closeHeap; `tests/MemoryView.test.tsx › auto-closes when activeHeapCell is absent from the current memory` | — | todo |

## Shapes, DP and graph (`viz/ShapePanel.tsx`, `dp/DpTablePanel.tsx`, `graph/GraphPanel.tsx`)

| behaviour | web source | desktop test | status |
|---|---|---|---|
| A confirmed list/tree/trie type draws as a shape panel in the heap pane ("Type ×N"), replacing its raw cells | `viz/ShapePanel.tsx`; `tests/MemoryView.test.tsx › renders a ShapePanel instead of raw ListNode heap cells`; `tests/ShapePanel.test.tsx › renders header with type, count, and node boxes tagged data-cell-id` | — | todo |
| The shape's "raw" chip turns it off; "▸ shape view off for T — restore" brings it back | `tests/ShapePanel.test.tsx › escape toggle fires onToggleGeneric`; `tests/MemoryView.test.tsx › raw toggle brings the generic cells back, and the panel goes away` | — | todo |
| A payload change tints the node; a pointer change tints only the edge; the changed node scrolls into view | `tests/ShapePanel.test.tsx › payload change tints the node box; pointer change tints the edge only` | — | todo |
| Cycle back-edges arc; trie edges carry their character; terminal nodes are marked | `tests/ShapePanel.test.tsx › draws a cycle back-edge as an arc path`, `› renders trie edge char labels and marks terminal nodes` | — | todo |
| Clicking a shape node opens its detail (address, cell, allocation step); Esc, × or a step change closes it | `tests/ShapePanel.test.tsx › clicking a node opens the detail box with address and first-seen step`; `ShapePanel.tsx` useEscape | — | todo |
| A detected DP table draws inline in its variable's cell: mode, heat/show/raw chips, grid with indices | `viz/dp/DpTablePanel.tsx`; `tests/DpTablePanel.test.tsx › renders one cell per coord with index headers`; `tests/MemoryView.dp.test.tsx` (detection rows) | — | todo |
| Ghosted unwritten cells, the current write outlined, reads ringed; a missed read is dashed red with no arrow; one arrow per read | `tests/DpTablePanel.test.tsx › marks ghosts, current write, and reads`, `› marks a missed read differently and draws it no arrow`, `› draws one arrow per read` | — | todo |
| heat chip: writes ↔ reads shading (reads counted up to the current step) | `tests/DpTablePanel.test.tsx › heat chip shades cells by read count, dimming the not-yet-read ones`, `› heat chip returns to write-recency shading on a second click` | — | todo |
| show chip: values ↔ fill order | `tests/DpTablePanel.test.tsx › show chip replaces cell values with their fill order, leaving ghosts blank`, `› show chip returns to values on a second click` | — | todo |
| The current write's row and column headers are tinted, only those | `tests/DpTablePanel.test.tsx › tints the row and column header of the current write, and only those`, `› tints no header when no write lands this step` | — | todo |
| Large tables shrink to a 14px pitch, then scroll with sticky headers; tiny cells drop their digits | `viz/dp/dpLayout.ts`; `tests/DpTablePanel.test.tsx › shrinks a large table's cells and drops their digits`, `› keeps values and full-size cells on a table that fits` | — | todo |
| Clicking a DP cell opens its detail (value, write step, statement, operand values, winner, base case, read steps capped at 8) and never moves the step | `dp/provenance.ts`; `tests/DpTablePanel.test.tsx › clicking a cell opens a detail box with value and write step; never a player jump`, `› caps the read-step display at 8, then shows an ellipsis`, `› detail box shows the statement, the branch values, and the winner`, `› renders an unevaluable operand as ? and omits the winner line`, `› tags a base case`, `› asks for no explanation of a never-written cell`; `tests/MemoryView.dp.test.tsx › clicking a written DP cell explains the recurrence that produced it` | — | todo |
| A selected DP cell tints its operands and dependents (the cone); closing the detail clears it; Esc closes it | `dp/cone.ts`; `tests/DpTablePanel.test.tsx › selecting a cell tints its operands and its dependents distinctly`, `› clears the cone when the detail box closes`; `tests/dismissal.test.tsx › closes the cell detail with Escape` | — | todo |
| Keyed (map) memos draw as a sparse array keyed by key, with ghosted slots and key labels | `tests/DpTablePanel.test.tsx › labels keyed cells with their key and ghosts the unwritten slots`, `› keyed detail box header shows the real key, not the grid coord`, `› keyed detail box header uses the key even when it does not match the coord`, `› keyed 2D tables get no numeric headers (coords are a key projection, not keys)` | — | todo |
| 2-D tables get numeric row/column headers; 1-D keep a single index strip | `tests/DpTablePanel.test.tsx › 2D tables get numeric column and row headers`, `› 1D tables keep the single index strip and grow no 2D headers` | — | todo |
| DP raw chip demotes to the plain array and offers "▸ DP view off for x — restore" | `tests/DpTablePanel.test.tsx › escape hatch calls onToggleGeneric`; `tests/MemoryView.dp.test.tsx › raw toggle swaps back to the plain array cell and offers restore` | — | todo |
| "⇄ dp" chip promotes an undetected written array/vector/map to a DP table; the promotion survives stepping | `MemoryCell.tsx` dp-promote-toggle; `tests/MemoryView.dp.test.tsx › promotes an undetected array to a DP table when the dp chip is clicked`, `› keeps a promotion when the step changes` | — | todo |
| Graph tab: auto / graph / grid view toggle, always shown; an empty view says "nothing to show for this view" | `graph/GraphPanel.tsx`; `tests/graph/GraphPanel.test.tsx › keeps the view toggle visible (not stranded) when 'grid' has nothing to show`, `› renders nothing (null) for a non-graph program` | — | todo |
| Graph nodes and edges: weights, arrowheads on directed edges, heap as circles, BST on-path edges, list boxes with finger names and order below, cycle arcs, detached nodes, trie characters and end-of-word rings | `tests/graph/GraphPanel.test.tsx` (the other sixteen) | — | todo |
| Clicking a graph node shows "node N — inspected at step S"; Esc or × closes it | `GraphPanel.tsx` selected, useEscape | — | todo |

## UB report (`viz/ub/UbPanel.tsx`, `diagnose.ts`)

| behaviour | web source | desktop test | status |
|---|---|---|---|
| On the faulting step a UB panel sits above memory: category title, address when known, step, what happened, why it is undefined, the raw memcheck line, "execution stopped" | `tests/ub/UbPanel.test.tsx` (all nine); `tests/ub/AppUb.test.tsx › reports an out-of-bounds write as a classified diagnosis`, `› keeps the raw memcheck line available alongside the explanation`, `› classifies a double delete differently from a bad write` | — | todo |
| No UB panel on a clean program or on the steps before the fault | `tests/ub/AppUb.test.tsx › shows no panel at all for a clean program`, `› does not report UB on the steps before the fault` | — | todo |
| The faulting line is tinted red with a cross instead of the yellow current line | `App.tsx` errorLine = ub line | — | todo |

## Distribution (web only)

| behaviour | web source | desktop test | status |
|---|---|---|---|
| The VSCode extension hands the active file over in the URL fragment (`#code=<base64url>`) and the page loads it instead of the sample | `handoff.ts`; `tests/AppHandoff.test.tsx › loads the handed-off source into the editor instead of the sample`, `› keeps the sample program when there is no hand-off`; `tests/handoff.test.ts` | — | web-only (VSCode hand-off; the desktop opens files) |
| `&run=1` in the fragment traces on load | `tests/AppHandoff.test.tsx › traces immediately when the hand-off asks for it` | — | web-only (URL fragment API) |
| A second hand-off to an open page (hashchange) replaces the code and re-traces | `tests/AppHandoff.test.tsx › picks up a second hand-off delivered to an already-loaded page` | — | web-only (URL fragment API) |
| The API base comes from `window.__CPP_TUTOR_API`, else `VITE_API`, else `http://localhost:8000`; CORS for the hosted split | `api/client.ts`; `tests/client.test.ts`; `deploy/README.md` | — | web-only (hosted distribution; the desktop records locally) |
| Favicon | `tests/favicon.test.ts` | — | web-only (browser tab icon) |
