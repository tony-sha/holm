"use strict";
// Both language documents and snapshots remain readable with JavaScript disabled.
const controls = document.querySelector(".scene-controls");
if (controls) {
  controls.hidden = false;
  const selectScene = (scene) => {
    document.querySelectorAll("[data-scene]").forEach((button) => {
      button.setAttribute("aria-pressed", String(button.dataset.scene === scene));
    });
    document.getElementById("scene-original").hidden = scene !== "original";
    document.getElementById("scene-preview").hidden = scene !== "preview";
  };
  controls.addEventListener("click", (event) => {
    const button = event.target.closest("button[data-scene]");
    if (button) selectScene(button.dataset.scene);
  });
  selectScene("original");
}
document.querySelectorAll("[data-language]").forEach((link) => {
  link.addEventListener("click", () => {
    const target = new URL(link.href);
    target.hash = window.location.hash;
    link.href = target.href;
  });
});
