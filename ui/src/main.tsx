import { render } from "solid-js/web";
import "../../suite/tokens.css";
import "./style.css";
import { App } from "./App";

const root = document.getElementById("app");
if (root) render(() => <App />, root);
