// Reloads the extension after an update of Eclipse replaced its files.
//
// The installer writes the new files into the folder from which the browser loaded the
// extension, but the browser keeps running the old ones. Only files of this folder are read.
import { BUILD } from "../build.js";

const STAMP = /^export const BUILD = "([0-9a-f]{64})";$/m;

// `current`: the build of the code that is running.
export async function renew(current = BUILD) {
  try {
    const response = await fetch(chrome.runtime.getURL("build.js"), { cache: "no-store" });
    const found = (await response.text()).match(STAMP)?.[1];
    if (!found || found === current) return false;
    // Once for each build, so that a browser that keeps the old files is not reloaded forever.
    const { renewedFor } = await chrome.storage.local.get("renewedFor");
    if (renewedFor === found) return false;
    await chrome.storage.local.set({ renewedFor: found });
    chrome.runtime.reload();
    return true;
  } catch {
    return false; // The files are missing, for example during an installation.
  }
}
