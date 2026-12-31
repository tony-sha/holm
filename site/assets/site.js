"use strict";
// Both language documents and snapshots remain readable with JavaScript disabled.
const controls = document.querySelector(".scene-controls");
if (controls) {
  const buttons = Array.from(controls.querySelectorAll("button[data-scene]"));
  const panels = Array.from(document.querySelectorAll("[data-scene-panel]"));
  if (buttons.length > 0 && panels.length > 0) {
    controls.hidden = false;
    const selectScene = (scene) => {
      buttons.forEach((button) => {
        button.setAttribute("aria-pressed", String(button.dataset.scene === scene));
      });
      panels.forEach((panel) => {
        panel.hidden = panel.dataset.scenePanel !== scene;
      });
    };
    controls.addEventListener("click", (event) => {
      const button = event.target.closest("button[data-scene]");
      if (button) selectScene(button.dataset.scene);
    });
    const initial = buttons.find((button) => button.getAttribute("aria-pressed") === "true") || buttons[0];
    selectScene(initial.dataset.scene);
  }
}
document.querySelectorAll("[data-language]").forEach((link) => {
  link.addEventListener("click", () => {
    const target = new URL(link.href);
    target.hash = window.location.hash;
    link.href = target.href;
  });
});

const quickstart = document.querySelector(".quickstart");
quickstart.querySelectorAll("[data-copy]").forEach((button) => {
  const label = button.textContent;
  let timer;
  button.hidden = false;
  button.addEventListener("click", async () => {
    const command = document.getElementById(button.dataset.copy).textContent;
    clearTimeout(timer);
    button.textContent = label;
    try {
      await navigator.clipboard.writeText(command);
      button.textContent = quickstart.dataset.copied;
      timer = setTimeout(() => { button.textContent = label; }, 1800);
    } catch {
      window.prompt(quickstart.dataset.prompt, command);
    }
  });
});

const sandbox = document.getElementById("sandbox");
const panel = sandbox.querySelector(".decision-panel");
const presets = sandbox.querySelectorAll("[data-preset]");
const responseStatus = document.getElementById("response-status");
const output = document.getElementById("response-json");
const idea = document.getElementById("custom-idea");
const custom = panel.querySelector('[value="__custom__"]');
const surface = document.getElementById("pin-surface");
const cursor = surface.querySelector(".pin-cursor");
const pins = document.getElementById("pins");
const editor = sandbox.querySelector(".pin-editor");
const note = document.getElementById("pin-note");
const previousPin = document.getElementById("pin-prev");
const nextPin = document.getElementById("pin-next");
const maxPins = 30;
let points = [];
let selectedPin = 0;
let preset;
let startedAt;

function waitForDecision() {
  output.textContent = "";
  output.hidden = true;
  responseStatus.textContent = responseStatus.dataset.waiting;
}

function selectPin(index) {
  selectedPin = index;
  Array.from(pins.children).forEach((pin, i) => {
    pin.setAttribute("aria-pressed", String(i === index));
  });
  editor.hidden = !points.length;
  previousPin.disabled = points.length < 2;
  nextPin.disabled = points.length < 2;
  note.value = points[index]?.note ?? "";
  document.getElementById("pin-count").textContent = (index + 1) + " / " + points.length;
}

function renderPins(index) {
  pins.replaceChildren();
  points.forEach(({ x, y }, i) => {
    const pin = document.createElement("button");
    pin.type = "button";
    pin.textContent = i + 1;
    pin.setAttribute("aria-label", pins.dataset.label + " " + (i + 1));
    pin.style.setProperty("--x", (x * 100) + "%");
    pin.style.setProperty("--y", (y * 100) + "%");
    pin.addEventListener("click", () => selectPin(i));
    pins.append(pin);
  });
  document.getElementById("pin-limit").hidden = points.length < maxPins;
  selectPin(index);
}

previousPin.addEventListener("click", () => selectPin((selectedPin + points.length - 1) % points.length));
nextPin.addEventListener("click", () => selectPin((selectedPin + 1) % points.length));
document.getElementById("pin-delete").addEventListener("click", () => {
  points.splice(selectedPin, 1);
  renderPins(Math.min(selectedPin, points.length - 1));
  if (!points.length) surface.focus();
  waitForDecision();
});
note.addEventListener("input", () => {
  points[selectedPin].note = note.value;
});

function coordinate(value) {
  return Number(Math.min(1, Math.max(0, value)).toFixed(2));
}

// Keyboard users can position the crosshair before activating the canvas button.
const arrows = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
let cursorX, cursorY;
surface.addEventListener("keydown", (event) => {
  if (!Object.hasOwn(arrows, event.key)) return;
  event.preventDefault();
  const [dx, dy] = arrows[event.key];
  cursorX = coordinate(cursorX + dx * 0.01);
  cursorY = coordinate(cursorY + dy * 0.01);
  cursor.style.setProperty("--x", (cursorX * 100) + "%");
  cursor.style.setProperty("--y", (cursorY * 100) + "%");
  cursor.hidden = false;
});
surface.addEventListener("blur", () => { cursor.hidden = true; });
surface.addEventListener("click", (event) => {
  if (points.length >= maxPins) return;
  const rect = surface.getBoundingClientRect();
  const x = event.detail ? coordinate((event.clientX - rect.left) / rect.width) : cursorX;
  const y = event.detail ? coordinate((event.clientY - rect.top) / rect.height) : cursorY;
  points.push({ x, y, note: "" });
  renderPins(points.length - 1);
  waitForDecision();
  if (!event.detail) note.focus();
});

function resetSandbox(next) {
  preset = next;
  panel.reset();
  idea.setCustomValidity("");
  for (const button of presets) {
    const active = button.dataset.preset === preset;
    button.setAttribute("aria-pressed", String(active));
    document.getElementById(button.dataset.preset).hidden = !active;
  }
  sandbox.querySelector(".terminal-request").textContent = document.getElementById(preset).dataset.request;
  document.getElementById("request-preset").textContent = preset;
  cursorX = 0.5;
  cursorY = 0.5;
  cursor.hidden = true;
  points = [{ x: 0.8, y: 0.3, note: pins.dataset.example }];
  renderPins(0);
  waitForDecision();
  startedAt = Date.now();
}

presets.forEach((button) => {
  button.addEventListener("click", () => resetSandbox(button.dataset.preset));
});
document.getElementById("sandbox-reset").addEventListener("click", () => resetSandbox(preset));

idea.addEventListener("input", () => {
  custom.checked = true;
  idea.setCustomValidity("");
});
custom.addEventListener("click", () => idea.focus());
panel.addEventListener("input", waitForDecision);
panel.addEventListener("submit", (event) => event.preventDefault());

function returnDecision(action) {
  const selections = {};
  let annotations = [];
  if (preset === "compare_options") {
    selections.direction = [panel.elements.direction.value];
    if (custom.checked) {
      const text = idea.value.trim();
      if (!text) {
        idea.setCustomValidity(idea.placeholder);
        idea.reportValidity();
        return;
      }
      annotations.push({ section_id: "direction", target_type: "item", target_id: "__custom__", note: text });
    }
  } else if (preset === "visual_qa") {
    annotations = points.map((point) => ({
      section_id: "dashboard", target_type: "point", target_id: "activity", ...point
    }));
  } else {
    selections.risks = new FormData(panel).getAll("risks");
  }

  // Match the submitted result in holm-cli, including the original action label.
  const now = Date.now();
  const result = {
    ok: true,
    request_id: "preview_" + startedAt,
    status: "submitted",
    action_id: action.dataset.action,
    action_label: action.dataset.label,
    values: {},
    comment: "",
    selections,
    annotations,
    resolved_at_ms: now,
    elapsed_ms: now - startedAt,
    degraded_components: []
  };
  output.textContent = JSON.stringify(result, null, 2);
  output.hidden = false;
  output.scrollTop = 0;
  responseStatus.textContent = responseStatus.dataset.returned;
  output.focus({ preventScroll: true });
  responseStatus.scrollIntoView({ block: "nearest" });
}

panel.querySelectorAll("[data-action]").forEach((action) => {
  action.addEventListener("click", () => returnDecision(action));
});
resetSandbox("compare_options");
sandbox.hidden = false;
document.querySelector(".sandbox-link").hidden = false;
