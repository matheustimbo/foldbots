/** What a driver prints of a run that failed. An address in it may bring the code of a link, which opens the space: that is left out. */
export const tellable = (text) => text.replace(/(pair(?:#|%23))[^\s"'`<>\\)]+/gi, "$1…");
