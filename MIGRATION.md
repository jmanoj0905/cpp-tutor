# Desktop comparison with the web release

The reference is [the original main at eb2aa6b](https://github.com/jmanoj0905/cpp-tutor/tree/eb2aa6be5fbc5a36ecdcc912d26366664c103dde). The desktop replaces local editing, recording, decoding, playback and inspection. The hosted site, container distribution and VS Code extension remain separate on `legacy-web`.

## What matched on macOS arm64

| Check | Result |
| --- | --- |
| Steps and visible memory on the original 76-case corpus | 4 exact matches, 71 with previously classified differences and one previously recorded improvement. Zero unexplained differences. |
| Output and user calls on 76 runnable recordings | The complete sequence of stdout changes matched. The call check also verifies names, depth, arguments and returns with the exceptions below. |
| Web and Rust analyses on identical decoded inputs | 380 of 380 matched. Each of 76 runnable programs was tested for calls, shapes, graph, heap and DP. |
| Independent recordings for the analyses | 6 exact matches, 51 matching after step alignment, 20 differences. The strict command returns 1. |
| Desktop rendering | 18 Metal captures covering successful playback, compile errors, invalid reads, containers and all analysis views. These are visual checks, not pixel comparisons. |

The corpora differ. The visual comparison includes a compile-error response without a trace. The independent analysis comparison excludes that response, adds two stress cases and includes a single-row compile-error trace. Its 77 cases therefore include 76 executable programs.

## What the learner sees differently

| Cases | Difference |
| --- | --- |
| 2 DP programs | At the first aligned step, seven stairs cells and twelve grid cells are shown as unallocated instead of uninitialized. Subsequent aligned cell values agree. |
| 6 graph and recursion programs | Active nodes can change at a call or scope boundary. In shortestPathDAG the web recording also briefly implies 82,130,317 nodes from a stale storage slot. Rust displays the in-bounds container. |
| 8 list, tree and trie programs | Rust shows constructor parameters. The label has what was written, `ListNode::ListNode(1)`; `this` is in the call's detail. A new node may appear earlier. This affects call labels, pointer markers, visited nodes and traversal order. |
| 3 call histories | Library frames have no names in the new recorder: the ones around a `qsort` callback show as one call, "library code". Every call the library makes to `cmp` has its own box, eight in all, where the web app joined the ones at the same stack address into four. A callback written on one line also keeps a step for each call. The old stack walk split `main` in the statics and STL tree examples. Rust shows one invocation, with the previously missing return value 12 in the tree example. |
| 1 capped Fibonacci run | Both stop at 2,000 displayed steps. Rust omits repeated line stops and reaches 448 calls and 437 returns. The web app reaches 274 calls and 259 returns. A separate recursive implementation verifies both prefixes in order, including depth and return values. This does not establish equality of the 792 unmatched timeline rows. |

Since 0.2.0 the desktop has its own design, and the site is no longer its reference: see [what is different since 0.2.0](#since-020). Up to 0.1.0 it looked and behaved like the web site: the same colours, the same font (JetBrains Mono), the same boxes, arrows and spacing, and the same clicks and keys. This was checked case by case against the site at 1440×900 and 1280×800 (that check now compares the app with its own accepted screens). Each of the 162 site behaviours listed in `tests/ui-parity/behaviour.md` has a passing desktop test, or is marked as redesigned, web-only, desktop-only or a site bug that was not copied, with the reason. A few differences are deliberate:

- The command palette (Cmd+K) is kept. The site has one in its code but never shows it.
- Language, files and commands are also in the menu bar: the Mac's own, or the window's on Windows and Linux.
- Cmd +, Cmd − and Cmd 0 make the text bigger, smaller and normal. The site stores a text-size setting but never uses it.
- A pointer that points nowhere valid gets a short dashed red arrow, so it is easy to spot. The site draws no arrow there.
- A pointer to an object that is just being constructed is not drawn as dangling, although the object shows only from the next step on.
- A DP cell without a value yet shows `?`. The full `<UNINITIALIZED>` is in its detail.
- Cmd+F opens a find bar in the editor, in place of the browser's own find. Its match highlights use Chrome's find colours, because the site has no colours of its own for this.
- Cmd+Enter inside the editor runs the program, as the site's help promises. On the site the editor swallows that key and adds a blank line instead; that bug was not copied.
- Step counts differ from the site's, because the new recorder skips repeated stops on the same line, merges a crash's two stops and stops on a function's closing brace. Usually it is one step fewer. For recursion it can be much more: the Fibonacci example takes 45 steps on the desktop and 70 on the site. In the capped Fibonacci run, the desktop gets through 448 calls in the same 2,000 steps, where the site gets through 274. Step numbers, the step counter and the marks under the slider follow the desktop's own steps.

- The desktop shows up to 200,000 steps of a run and records up to 3,000,000 instructions; the site stops at 2,000 and 30,000. All comparisons run the desktop at the site's limits (`--limits legacy`).
- Steps show while the program is still running. The site waits for the end. Stop, or Esc, keeps what has been recorded so far. After that Esc only closes what is open over the run: **⌘E** or *Edit code* goes back to the code.
- A trace ends when more than 2,500 calls are open at once, and says that a recursive call may never reach its base case.

### Since 0.2.0

- Pointers show the exact address they hold, and their arrows end on that very element or field. Null, freed, one-past-the-end and unknown pointers say so. References say what they refer to, and show the address on a click.
- Arrays and sequences carry an index above each element. A `bitset` is indexed from its lowest bit, as `bs[i]` is; the site numbers it from the left.
- 64-bit integers, small enums and bit fields are exact. The site rounds integers past 2^53 and reads small enums and bit fields with their neighbours' bytes.
- A container whose line has not run yet is "not set yet", and one whose destructor ran is "destroyed". The site shows the library's internals there.
- Calls are labelled with the values they were passed, not with what a parameter holds later.
- Steps are counted from 1 everywhere, line numbers are normal by default, and settings are kept.
- Step always moves one step. Breakpoints have their own buttons, and Over and Out cross a call.
- Every compile error is listed, with its line and a hint, and the list stays while the program is corrected.
- The call tree shows before the other analyses are done, and `Analysing…` stands after the tabs once the analyses have run for 300 ms, until the rest is in.
- In a crash or memory error, the C library's own frames name the library instead of a source file and line: `raise (in /usr/lib/…/libc.so.6)`, not `raise (raise.c:26)`. The program's own frames keep their file and line. In return every run is about 60 ms faster.

### Since 0.2.1

- A program that reads input gets an input field, and says when it read past the end of what was typed there. Programs that start threads finish recording.
- The variable a function returns shows while the function runs, and a local whose line has not run yet is "not set yet". Containers inside containers and pairs inside pairs show all they hold, also while a loop goes through them.
- Arrays, and the rows and columns of tables, carry the names of the variables that point into them, such as `l`, `r` and `mid`, or the `top` of a stack. *Mark indices on arrays* in the command palette turns this off.
- In a set, a map or a heap only the new item lights up, not the ones that moved. A string that is replaced lights up whole.
- Doubly linked and multilevel lists are drawn as lists, in rows that fit the pane, and nodes keep their places when links are turned around. Trie nodes show their letters.
- The Graph tab keeps to one subject for a run, and marks the node, cell or edge the program is at. Hand-written heaps and graphs of objects have a tab too.
- Calls are labelled with what they were given: values, `{10}` for a node, and the name of a table that is only passed along. Folded callers show first the arguments that differ.
- The table view (`⇄ dp`) is offered only where the program works entries out from other entries or keeps what a call found.
- `auto [a, b]` shows `a` and `b` as variables.

### Since 0.3.0

- The title bar and the top strip are one: the name and the Visualize button. The file, the language and Open are in the menu bar.
- The functions that wait for a call stay open. One that is folded by hand stays folded until the next run.
- Every variable starts as a plain array or list, a DP table too. Its `dp` button shows the table.
- Lists inside lists take one row each, pairs read `(1, 4)`, and the type is said once, as in "4 lists of (first, second)".
- A string is its text, and opens into numbered characters on a click or while an index variable points into it.
- The tree of a priority queue is drawn in its own box and stays while stepping.
- A function's last brace is a step only when the function ends there. GCC also gives it to the clean-up of a list such as `{1, 2, 3}`, in the middle of the function.
- What has no value yet is never marked as changed.
- **Fit** in the call tree always shows the whole tree. When the boxes are too small for their names, the call that runs is named below the tree, and + and − zoom about it.
- The output keeps one height for the whole run, sized to all that it prints, at most 30 % of the column. It starts with a whole line and follows the end.
- A tree in the heap is drawn closer together, then smaller, until all of it shows. The node a word ends at has a double border.
- The names of variables that point into a table stand beside its numbers, not on them. The cells of a grid carry no visit numbers: pointing at one says it.
- In the Graph tab only the nodes the running function works on are yellow, not where `head` or `root` always point.
- An object made with `new Node` is headed `Node`, not as a list of one. A block's address shows only where something visible points to it.
- `main` ends as "finished", and the heap says how many blocks were never freed.
- A run that ends early says how: no value returned, an impossible division, or a program that gave up. Its last step is kept.
- Variables that a loop declares do not hide the outer one of the same name before their line has run.
- A variable that a loop declares again reads "not set yet" until its line has run in this round, not the value of the round before.
- The `i` of `for (auto i : a)` is an element, and is not drawn as an index because an earlier loop had an index `i`.
- *graph* and *grid* in the Graph tab show the same picture as *auto* when that is what it chose.
- Variables the compiler makes are hidden. *Show the compiler's own variables* in the command palette brings them back.
- The app is dark by default. The View menu and the command palette have the light theme, and one that goes with the system.
- A recording that stops at a limit is no longer called an error, and its step count ends in `+`.
- A compile error about something from C++20 or C++23, such as `contains` on a set, says that programs are compiled as C++17.

Browser handoff and hosted distribution are specific to the web version. The new recorder still uses Linux GCC and Memcheck in Docker. Direct execution on macOS is disabled. The experimental recorder did not demonstrate full memory coverage or a hard memory cap.

## Reproduce the checks

Start with a full Git clone and a running Docker service. Build the desktop using `./install.sh`. Only the reference tests need Node and the legacy tracer. With the adjacent legacy checkout described in the [README](README.md), run from the Rust checkout

```sh
docker build -t cpp-tutor-tracer:dev ../cpp-tutor-web/tracer
scripts/compare-web.sh
```

The script exports the archived frontend into a temporary directory, uses the saved web fixtures and records ten additional programs with the legacy image. A test-only patch represents very large consecutive graph node ranges compactly. The script checks the original per-case counts and output histories, runs the strict analysis comparison, then runs the same-input replay even when the comparison reports differences. It prints the location of both reports and preserves the strict exit status.

To run the full Rust suite, set `CPP_TUTOR_GATE_DIR` to the printed comparison directory. This uses its independent reference recordings.

```sh
export CARGO_TARGET_DIR="$HOME/.cache/cpp-tutor/target"
CPP_TUTOR_DOCKER=1 CPP_TUTOR_GATE=1 cargo test --release --locked --workspace -- --include-ignored
scripts/review-app.sh
```
