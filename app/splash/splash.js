// First-run choices and startup progress for the app shell.

/**
 * The only element of this kind on the splash page.
 * @template {keyof HTMLElementTagNameMap} Tag
 * @param {Tag} tag The element's tag name.
 * @returns {HTMLElementTagNameMap[Tag]} The element.
 */
const only = (tag) => {
  const found = document.querySelector(tag);
  if (found === null) {
    throw new Error(`the splash page has no ${tag} element`);
  }
  return found;
};

const commands = window.__TAURI__.core;
const status = only("output");
const form = only("form");
const address = only("input");
const [download, startEmpty] = form.querySelectorAll("button");

/**
 * Show a startup status line.
 * @param {string} text The line to show.
 */
const setStatus = (text) => {
  status.value = text;
};

/**
 * Lock or unlock the first-run choices.
 * @param {boolean} busy Whether a choice is being carried out.
 */
const setBusy = (busy) => {
  for (const control of [address, download, startEmpty]) {
    control.disabled = busy;
  }
};

/**
 * Carry out a first-run choice. The command resolves to the status line to show once it
 * has started the server; on failure the choices unlock again.
 * @param {string} startingText The status line while the command runs.
 * @param {() => Promise<string>} start Runs the command.
 * @returns {Promise<void>} Settles when the command has.
 */
const choose = async (startingText, start) => {
  setBusy(true);
  setStatus(startingText);
  try {
    setStatus(await start());
    form.hidden = true;
  } catch (error) {
    setStatus(String(error));
    setBusy(false);
  }
};

const main = async () => {
  window.setStatus = setStatus;
  download.addEventListener("click", () => {
    if (address.reportValidity()) {
      void choose("Connecting to the desktop", () =>
        commands.invoke("install_snapshot", { url: address.value }),
      );
    }
  });
  startEmpty.addEventListener("click", () => {
    void choose("Creating an empty database", () => commands.invoke("start_empty"));
  });
  try {
    if (await commands.invoke("startup_state")) {
      setStatus("No news on this device yet");
      form.hidden = false;
    }
  } catch (error) {
    setStatus(String(error));
  }
};

await main();
