// The editor inside a chat: the same page as `tela serve`'s, with the compiler written into it (`src/mcp.rs` adds it
// as the element `tela-wasm`) in place of the server.

import { render } from "solid-js/web";
import "../../suite/tokens.css";
import "./style.css";
import { useBackend } from "./api";
import { App } from "./App";
import { connect } from "./chat";
import { editor } from "./store";

declare const TELA_VERSION: string;

const root = document.getElementById("app");
if (root)
  connect(TELA_VERSION)
    .then(({ backend, theme }) => {
      useBackend(backend);
      if (theme) editor.setTheme(theme);
      render(() => <App />, root);
    })
    .catch((e: unknown) => {
      root.textContent = `The editor could not start: ${(e as Error).message}`;
    });
