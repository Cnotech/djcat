export function samplePosterPalette(picture) {
  const canvas = document.createElement('canvas');
  canvas.width = canvas.height = 24;
  const context = canvas.getContext('2d');
  if (!context) return null;
  context.drawImage(picture, 0, 0, canvas.width, canvas.height);
  const pixels = context.getImageData(0, 0, canvas.width, canvas.height).data;
  const buckets = new Map();
  for (let i = 0; i < pixels.length; i += 4) {
    if (pixels[i + 3] < 128) continue;
    const red = pixels[i], green = pixels[i + 1], blue = pixels[i + 2];
    const brightest = Math.max(red, green, blue);
    const darkest = Math.min(red, green, blue);
    const weight = (1 + (brightest - darkest) / 80) * (brightest < 25 || darkest > 235 ? .22 : 1);
    const key = (red >> 5) * 64 + (green >> 5) * 8 + (blue >> 5);
    if (!buckets.has(key)) buckets.set(key, { red: 0, green: 0, blue: 0, weight: 0 });
    const bucket = buckets.get(key);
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
  const tone = (color, limit) => {
    const scale = limit / Math.max(limit, ...color);
    return color.map(value => Math.round(8 + value * scale)).join(' ');
  };
  return [tone(dominant, 55), tone(accent, 127)];
}
