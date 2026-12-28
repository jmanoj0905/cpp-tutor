# The launch site

The page at [cpp-tutor.jmanoj.pages.dev](https://cpp-tutor.jmanoj.pages.dev): a film of ten seconds that turns into a live 3D page, and a small player for five recorded programs. Static files, no framework, no 3D library, nothing at run time that is not in this folder.

You need Node 24 and Google Chrome. Making the film also needs ffmpeg with libx264 and libsvtav1.

```sh
npm ci
npm run dev              # the page, from source
npm test                 # everything that can be checked without a browser
npm run build            # into dist/
node tools/check.mjs     # uses dist/ as a visitor would, in Chrome with its GPU: 8 minutes
```

`node tools/check.mjs --dev links` runs only the checks with "links" in their name, on the source. CI runs the tests and the build. It has no graphics card, so run the browser checks here before you publish.

## How it works

The film and the page are one scene. Everything in it is worked out from a clock: `filmState(t)` for the film, `worldAt(u)` for the page, where `u` is how far the page is scrolled, in beats. The film is that scene drawn slowly, 72 pictures added up for each frame. Its last picture is the first of the page, so there is nothing to hide when the video goes.

| Path | What it is |
|---|---|
| `index.html` | All the words, and the still pictures for reduced motion, no WebGL and no script |
| `src/world/` | What is where at a time: the field, the threads, the camera, one file for each scene. Pure functions |
| `src/render/`, `src/gl/` | Draws it: once while something moves, then 48 more to a better picture, then nothing |
| `src/film/` | The film's own timing, and the white page it starts on |
| `src/page/` | Film, scrolling, words, sound button, and lower resolution for a slow graphics card |
| `src/player/` | The player. Its look is the app's |
| `src/sound/` | Every sound is made in code |
| `src/data/` | The recordings. The values and addresses on the page come from here |

Everything shown was recorded by cpp-tutor. Tests compare the scenes with the recordings, so a wrong address or a wrong step fails.

## Making things again

Commit what these write.

| After a change to | Run | Needs |
|---|---|---|
| a program in `programs/` or the examples of the app | `node tools/record.mjs` | Docker, Rust |
| the look of the app | `node tools/shots.mjs` | Docker, the built app |
| the characters the 3D world writes | `node tools/glyphs.mjs` | |
| what a beat looks like | `node tools/stills.mjs`, or with the names of the beats | |
| the film, its sound, or the landing picture | `node tools/film.mjs` | ffmpeg, half an hour, 400 MB in `.film/` |

`node tools/film.mjs --draft wide` is a quick look at the film. Delete `.film/` afterwards.

## Publishing

```sh
node tools/publish.mjs        # tests, builds, checks the film, and prints the command
node tools/publish.mjs --go   # runs it too
```

It refuses while something is not committed, or a file that a page names is missing. The rest of `node tools/check.mjs` is yours to run first.

The address is a branch of the Cloudflare Pages project that serves the portfolio at jmanoj.pages.dev. **The same `wrangler pages deploy` without `--branch cpp-tutor` would replace the portfolio**, so always publish with this tool.

The page offers the version in `crates/app/Cargo.toml`. In the `builds` table in `src/facts.ts`, replace each `bytes: 0` with the exact byte count of the GitHub release asset ending in that row's `suffix`. Delete the row if that file will not ship. The first file for a system and chip goes on the buttons. Vite puts every link in the HTML, even for visitors without JavaScript. Publishing stops if a size is zero or a file is missing or has another size.
