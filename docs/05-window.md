# Step 5: the window

Read `window.rs` first, then the script at the end of `window.html`.

```sh
cargo run -- window
```

## How it works

The program contains a very small web server. The browser sends the script and the safety rules that are switched off, and the server answers with JSON: the tree after every command, every change made to the disk, and the result of every crash. Picking a square sends a second request that explains it.

## Things to try

1. Switch off "Sync the database" and pick a red square near the end. Which commits are gone, and where did the only good copy go?
2. Switch off "Use a log". Why does "none arrived" stay green?
3. Move the slider under "The tree" to see the root split between lines 1 and 3.

## Questions worth being able to answer

**Why a browser page and not a normal desktop window?**
It needs no extra libraries, works on every system, and the browser already knows how to draw text, buttons and lines.

**Can other people reach the server?**
No. It listens on `127.0.0.1`, which only this computer can reach. It also refuses requests that come from other websites open in the same browser, by checking the `Host` and `Origin` headers.

**Why does every request send the whole script?**
Then the server has nothing to remember, so there is nothing that can get out of step with the page.

**Why are keys sent as text and not as numbers?**
JavaScript numbers are only exact up to about 9 quadrillion (2^53). Keys here can be larger.
