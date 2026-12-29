/**
 * The map that bends what is behind a rounded glass shape: strongest at its
 * rim, nothing in its middle. Red moves pixels sideways and green up or down.
 */
export function bend(width: number, height: number, radius: number, band: number): string {
  const canvas = document.createElement("canvas");
  canvas.width = Math.ceil(width / 2);
  canvas.height = Math.ceil(height / 2);
  const context = canvas.getContext("2d")!;
  const image = context.createImageData(canvas.width, canvas.height);
  for (let row = 0; row < canvas.height; row++) {
    for (let column = 0; column < canvas.width; column++) {
      const x = column * 2 + 1 - width / 2;
      const y = row * 2 + 1 - height / 2;
      const cornerX = Math.abs(x) - (width / 2 - radius);
      const cornerY = Math.abs(y) - (height / 2 - radius);
      // How far it is to the rim, and which way.
      let depth = radius - Math.max(cornerX, cornerY);
      let [outX, outY] = cornerX > cornerY ? [1, 0] : [0, 1];
      if (cornerX > 0 && cornerY > 0) {
        const length = Math.hypot(cornerX, cornerY);
        depth = radius - length;
        [outX, outY] = [cornerX / length, cornerY / length];
      }
      const strength = 127 * Math.max(0, 1 - Math.max(depth, 0) / band) ** 2.2;
      const at = (row * canvas.width + column) * 4;
      image.data[at] = 127.5 - strength * outX * Math.sign(x);
      image.data[at + 1] = 127.5 - strength * outY * Math.sign(y);
      image.data[at + 2] = 128;
      image.data[at + 3] = 255;
    }
  }
  context.putImageData(image, 0, 0);
  return canvas.toDataURL("image/png");
}
