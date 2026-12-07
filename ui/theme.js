/* Applied before the body paints so a stored theme never flashes light. */
(function () {
  var allowed = ["light", "emerald", "ice", "sapphire"];
  var stored = null;
  try {
    stored = localStorage.getItem("qcaa-theme");
  } catch (error) {
    stored = null;
  }
  document.documentElement.dataset.theme = allowed.indexOf(stored) >= 0 ? stored : "light";
})();
