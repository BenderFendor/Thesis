// The Rust shell reports startup progress through this function.
window.setStatus = (text) => {
  document.getElementById("status").textContent = text;
};
