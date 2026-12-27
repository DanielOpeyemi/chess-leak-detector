// Starts the Rust app. All the rest of the site is in app_bg.wasm.
const say = (text) => { const p = document.getElementById("boot-text"); if (p) p.textContent = text; };
if (location.protocol === "file:") {
  say("This page has to be online to run. Drag the site folder onto app.netlify.com/drop, then open the link you get.");
} else {
  import("./app.js").then((app) => app.default()).catch((err) => {
    console.error(err);
    say("The app couldn't start. Reload the page, or try a current version of Chrome, Safari, Firefox or Edge.");
  });
}
