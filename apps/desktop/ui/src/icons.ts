// Drawn here, because the content security policy allows no inline images.
const SVG = "http://www.w3.org/2000/svg";

const shapes = {
  up: "M5 15l7-7 7 7",
  down: "M5 9l7 7 7-7",
  left: "M15 5l-7 7 7 7",
  right: "M9 5l7 7-7 7",
  send: "M12 19V5M6 11l6-6 6 6",
  check: "M4 13l5.5 5.5L20 6",
  cross: "M5 5l14 14M19 5L5 19",
  gear: "M19.4 13.6a7.6 7.6 0 0 0 0-3.2l2-1.5-2-3.4-2.3 1a7.6 7.6 0 0 0-2.8-1.6L14 2.4h-4l-.3 2.5a7.6 7.6 0 0 0-2.8 1.6l-2.3-1-2 3.4 2 1.5a7.6 7.6 0 0 0 0 3.2l-2 1.5 2 3.4 2.3-1a7.6 7.6 0 0 0 2.8 1.6l.3 2.5h4l.3-2.5a7.6 7.6 0 0 0 2.8-1.6l2.3 1 2-3.4zM12 15.2a3.2 3.2 0 1 0 0-6.4 3.2 3.2 0 0 0 0 6.4z",
  ring: "M12 3a9 9 0 1 0 9 9"
};

export function icon(name: keyof typeof shapes, width = 2): SVGSVGElement {
  const svg = document.createElementNS(SVG, "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  svg.setAttribute("class", `icon ${name}`);
  const path = document.createElementNS(SVG, "path");
  path.setAttribute("d", shapes[name]);
  path.setAttribute("stroke-width", String(width));
  svg.append(path);
  return svg;
}

/** The white square of the button that stops a check. */
export function square(): SVGSVGElement {
  const svg = icon("send");
  const rect = document.createElementNS(SVG, "rect");
  for (const [name, value] of Object.entries({ x: 6, y: 6, width: 12, height: 12, rx: 1.5 })) rect.setAttribute(name, String(value));
  svg.setAttribute("class", "icon square");
  svg.replaceChildren(rect);
  return svg;
}
