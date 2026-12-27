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
