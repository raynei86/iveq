// Choosing a passage marks it in both languages, as the app shows the original of one.
const passages = [...document.querySelectorAll(".translation button")];
const originals = [...document.querySelectorAll(".vertical p")];
function choose(i) {
  passages.forEach((p, n) => p.setAttribute("aria-pressed", String(n === i)));
  originals.forEach((p, n) => p.classList.toggle("chosen", n === i));
}
passages.forEach((p, i) => p.addEventListener("click", () => choose(i)));
originals.forEach((p, i) => p.addEventListener("click", () => choose(i)));

// The main button offers the download for this computer. Without a match it stays a link to the list.
const agent = navigator.userAgent;
const system = /Android|iPhone|iPad/.test(agent) ? "phone" : /Windows/.test(agent) ? "windows" : /Mac/.test(agent) ? "mac" : /Linux/.test(agent) ? "linux" : null;
const main = document.querySelector("#main-download");
if (system && main.dataset[system]) main.textContent = main.dataset[system];
// Linux has three packages, so it goes to the list.
const link = { windows: "exe", mac: "dmg" }[system];
if (link) main.href = document.querySelector(`[data-asset="${link}"]`).href;
