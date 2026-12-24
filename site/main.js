// The main button offers the download for this computer. Without a match it stays a link to the list.
const agent = navigator.userAgent;
const system = /Android|iPhone|iPad/.test(agent) ? "phone" : /Windows/.test(agent) ? "windows" : /Mac/.test(agent) ? "mac" : /Linux/.test(agent) ? "linux" : null;
const main = document.querySelector("#main-download");
if (system && main.dataset[system]) main.textContent = main.dataset[system];
// Linux has three packages, so it goes to the list.
const link = { windows: "exe", mac: "dmg" }[system];
if (link) main.href = document.querySelector(`[data-asset="${link}"]`).href;
