import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { App } from "./App.js";
// Vite compiles this to CSS while building (see vite.config.ts), so the page
// receives styles only, never the Lattice compiler.
import "./styles/app.lattice";

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
