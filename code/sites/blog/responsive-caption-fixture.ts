/** A real-browser negative fixture; kept in TypeScript so the source hasher covers its bytes. */
export const BAD_DIAGRAM_CAPTION_HTML = `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<style>body{font:16px/1.5 sans-serif}.diagram figcaption{font-size:12px}</style>
<title>Diagram caption floor</title></head><body><h1>Readable page text</h1>
<figure class="diagram"><figcaption><span class="diagram-title">Example title</span> <a href="#">Full-size image</a></figcaption></figure>
</body></html>`;
