export function samplePosterPalette(picture: HTMLImageElement): [string, string] | null {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 24;
  const context = canvas.getContext('2d');
  if (!context) return null;
  context.drawImage(picture, 0, 0, canvas.width, canvas.height);
  const pixels = context.getImageData(0, 0, canvas.width, canvas.height).data;
  const buckets = new Map<number, { red: number; green: number; blue: number; weight: number }>();
  for (let i = 0; i < pixels.length; i += 4) {
    if (pixels[i + 3] < 128) continue;
    const red = pixels[i], green = pixels[i + 1], blue = pixels[i + 2];
    const brightest = Math.max(red, green, blue);
    const darkest = Math.min(red, green, blue);
    const weight = (1 + (brightest - darkest) / 80) * (brightest < 25 || darkest > 235 ? .22 : 1);
    const key = (red >> 5) * 64 + (green >> 5) * 8 + (blue >> 5);
    let bucket = buckets.get(key);
    if (!bucket) {
      bucket = { red: 0, green: 0, blue: 0, weight: 0 };
      buckets.set(key, bucket);
    }
    bucket.red += red * weight;
    bucket.green += green * weight;
    bucket.blue += blue * weight;
    bucket.weight += weight;
  }
  const colors = [...buckets.values()].sort((a, b) => b.weight - a.weight)
    .map(bucket => [bucket.red, bucket.green, bucket.blue].map(value => value / bucket.weight));
  const dominant = colors[0];
  if (!dominant) return null;
  const accent = colors.find(color => color.reduce((distance, value, index) => distance + Math.abs(value - dominant[index]), 0) > 96) || dominant;
  // Bound the gradient stops' luminance so the small, light card text stays readable.
  return [posterTone(dominant, .12), posterTone(accent, .065)];
}
function posterTone(color: number[], luminance: number) {
  const linear = color.map(channel => {
    const value = channel / 255;
    return value <= .04045 ? value / 12.92 : ((value + .055) / 1.055) ** 2.4;
  });
  const brightness = .2126 * linear[0] + .7152 * linear[1] + .0722 * linear[2];
  return linear.map(value => {
    const toned = brightness > luminance
      ? value * luminance / brightness
      : value + (1 - value) * (luminance - brightness) / (1 - brightness);
    const srgb = toned <= .0031308 ? 12.92 * toned : 1.055 * toned ** (1 / 2.4) - .055;
    return Math.round(srgb * 255);
  }).join(' ');
}
