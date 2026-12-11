(() => {
  const SMOOTHING = 0.6;
  const rad = (degrees) => (degrees * Math.PI) / 180;
  const fix = (value) => Number(value.toFixed(2));

  const corner = (radius, smoothing, budget) => {
    const s = Math.min(smoothing, budget / radius - 1);
    const p = Math.min((1 + smoothing) * radius, budget);
    const arc = 90 * (1 - s);
    const arcLength = Math.sin(rad(arc / 2)) * radius * Math.SQRT2;
    const alpha = (90 - arc) / 2;
    const c = radius * Math.tan(rad(alpha / 2)) * Math.cos(rad(45 * s));
    const d = c * Math.tan(rad(45 * s));
    const b = (p - arcLength - c - d) / 3;
    return { a: 2 * b, b, c, d, p, arcLength };
  };

  const outline = (width, height, requested) => {
    const budget = Math.min(width, height) / 2;
    const r = Math.max(0.5, Math.min(requested, budget));
    const { a, b, c, d, p, arcLength } = corner(r, SMOOTHING, budget);
    const abc = a + b + c;
    const arc = (x, y) => `a ${fix(r)} ${fix(r)} 0 0 1 ${fix(x)} ${fix(y)}`;
    return [
      `M ${fix(width - p)} 0`,
      `c ${fix(a)} 0 ${fix(a + b)} 0 ${fix(abc)} ${fix(d)}`,
      arc(arcLength, arcLength),
      `c ${fix(d)} ${fix(c)} ${fix(d)} ${fix(b + c)} ${fix(d)} ${fix(abc)}`,
      `L ${fix(width)} ${fix(height - p)}`,
      `c 0 ${fix(a)} 0 ${fix(a + b)} ${fix(-d)} ${fix(abc)}`,
      arc(-arcLength, arcLength),
      `c ${fix(-c)} ${fix(d)} ${fix(-(b + c))} ${fix(d)} ${fix(-abc)} ${fix(d)}`,
      `L ${fix(p)} ${fix(height)}`,
      `c ${fix(-a)} 0 ${fix(-(a + b))} 0 ${fix(-abc)} ${fix(-d)}`,
      arc(-arcLength, -arcLength),
      `c ${fix(-d)} ${fix(-c)} ${fix(-d)} ${fix(-(b + c))} ${fix(-d)} ${fix(-abc)}`,
      `L 0 ${fix(p)}`,
      `c 0 ${fix(-a)} 0 ${fix(-(a + b))} ${fix(d)} ${fix(-abc)}`,
      arc(arcLength, -arcLength),
      `c ${fix(c)} ${fix(-d)} ${fix(b + c)} ${fix(-d)} ${fix(abc)} ${fix(-d)}`,
      "Z",
    ].join(" ");
  };

  const image = (width, height, shape) => {
    const svg =
      `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}">` +
      `<path d="${shape}"/></svg>`;
    return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
  };

  const paint = (element) => {
    const width = element.offsetWidth;
    const height = element.offsetHeight;
    if (!width || !height) return;
    const style = getComputedStyle(element);
    const ratio = parseFloat(element.dataset.radius);
    const radius = ratio ? ratio * Math.min(width, height) : parseFloat(element.dataset.r) || 20;
    const ring = parseFloat(style.getPropertyValue("--ring")) || 3;
    const key = `${width}x${height}x${radius}x${ring}`;
    if (element.dataset.sq === key) return;
    element.dataset.sq = key;
    const outer = image(width, height, outline(width, height, radius));
    const innerWidth = Math.max(1, width - ring * 2);
    const innerHeight = Math.max(1, height - ring * 2);
    const innerShape = outline(innerWidth, innerHeight, Math.max(0.5, radius - ring));
    element.style.setProperty("--sq-outer", outer);
    element.style.setProperty("--sq-inner", inset(innerShape, ring, width, height));
  };

  const inset = (shape, ring, width, height) => {
    const svg =
      `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}">` +
      `<path transform="translate(${ring} ${ring})" d="${shape}"/></svg>`;
    return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
  };

  const observer = new ResizeObserver((items) => items.forEach((item) => paint(item.target)));
  const start = () => document.querySelectorAll(".sq").forEach((element) => observer.observe(element));
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start);
  else start();
})();
