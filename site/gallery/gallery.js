(() => {
  const filters = document.querySelector(".gallery-filters");
  const cards = Array.from(document.querySelectorAll(".tpl-card"));
  const sections = Array.from(document.querySelectorAll(".gallery-tier-section"));
  if (filters) {
    filters.hidden = false;
    filters.addEventListener("click", (event) => {
      const btn = event.target.closest("button[data-filter]");
      if (!btn) return;
      const target = btn.dataset.filter;
      filters.querySelectorAll("button[data-filter]").forEach((el) => {
        el.setAttribute("aria-pressed", String(el === btn));
      });
      cards.forEach((card) => {
        card.hidden = target !== "all" && card.dataset.style !== target;
      });
      sections.forEach((section) => {
        const hasVisible = Array.from(section.querySelectorAll(".tpl-card")).some((card) => !card.hidden);
        section.hidden = !hasVisible;
      });
    });
  }

  document.addEventListener("click", async (event) => {
    const btn = event.target.closest("button[data-copy-uri]");
    if (!btn) return;
    const uri = btn.dataset.copyUri || "";
    const copiedLabel = btn.dataset.copiedLabel || "Copied";
    const original = btn.textContent;
    try {
      await navigator.clipboard.writeText(uri);
      btn.textContent = copiedLabel;
      setTimeout(() => {
        btn.textContent = original;
      }, 1800);
    } catch {
      window.prompt(btn.dataset.promptLabel || "Copy deep link:", uri);
    }
  });
})();
