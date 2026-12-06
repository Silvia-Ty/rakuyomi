import render from "dom-serializer";

const unavailable = (name) => () => {
  throw new Error(
    `RakuYomi: parse5 "${name}" is not bundled; cheerio parses with htmlparser2 ` +
      "(to use parse5, pass _useHtmlParser2: false to cheerio.load)",
  );
};
export const parse = unavailable("parse");
export const parseFragment = unavailable("parseFragment");

// cheerio's static `$.html()` without options falls back to its default
// options and renders with parse5 even for documents parsed with
// htmlparser2. The nodes are always htmlparser2 (domhandler) nodes here, as
// parsing with parse5 is not bundled, so they are rendered with the
// serializer cheerio uses for htmlparser2. Like parse5 it keeps non-ASCII
// characters as they are and only escapes what HTML requires.
export const serializeOuter = (node) => render(node, { encodeEntities: "utf8" });
