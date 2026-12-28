/// <reference types="vite/client" />

/** vite-plugin-lattice compiles the file; the default export is its CSS. */
declare module "*.lattice" {
  const css: string;
  export default css;
}

declare module "*.csv?raw" {
  const content: string;
  export default content;
}
