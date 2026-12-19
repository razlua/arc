# ARC artwork

For the exact logo, open **Arc.svg** in a vector editor. The letters are custom paths. You don't need a font. **Arc-small.svg** has slightly wider spacing and straighter strokes for 16 and 20 pixel icons.

## Recreate the square graphic

1. Choose **Social Media Post** or create a **1080 × 1080 px** document.
2. Fill the canvas with **#101321** at 100% opacity. The RGB values are **16, 19, 33**.
3. Place **Arc-wordmark.png** at the top left at its original 1080 × 1080 size. Its transparent margins center the letters. For a finished graphic, open **Arc-1080.png**.
4. To approximate the lettering with text, type **ARC** in Archivo Black, tighten the spacing and lean the top of the letters right by 5°. Center the wordmark and size it to about **930 × 360 px**.
5. Apply one linear gradient across all three letters. On the 1080 px canvas, drag from about (125, 454) to (966, 624).

| Position | Color |
|---|---|
| 0% | #6FFFE2 |
| 34% | #7CCBFF |
| 68% | #B09BFF |
| 100% | #F29CFF |

Keep square corners for a social post. For the app tile, use a 230 px corner radius on a transparent canvas.

## Rebuild icons after changing the SVG

The project includes the exported files. To regenerate them, install Node.js and run these commands from the project root.

~~~powershell
npm install --no-save --package-lock=false @resvg/resvg-js@2.6.2
node tools/export-icons.cjs
cargo build --release --locked
~~~

Arc.ico contains 11 sizes from 16 to 256 px. Arc.rc embeds the icon group in the Windows executable. Arc.png supplies the header and README.

## Optional typeable logo

**Arc-Wordmark.ttf** contains just the letters A, R and C plus a space. Type ARC with regular styling and zero tracking. The slant is built in. Use about 420 px type on a 1080 px canvas, then center the visible letters. This font supplies the shapes. Apply the gradient separately or import Arc-wordmark.png for the finished colors.
