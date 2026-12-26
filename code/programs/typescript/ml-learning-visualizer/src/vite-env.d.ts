/// <reference types="vite/client" />

// Lattice stylesheets are imported for their effect only:
//     import "./styles/app.lattice";
// `vite build` emits a .css file for them, so there is no string to import.
declare module "*.lattice" {}

declare module "*.csv?raw" {
  const content: string;
  export default content;
}
