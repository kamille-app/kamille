/**
 * The build renders the one static shell at `/`, so the shell also names the
 * files of the landing page, and every other page downloaded them. This keeps
 * them for `/` only: a small script asks for them early there. The page's
 * code adds the stylesheet and waits for it, as for any other page.
 *
 * A script after a stylesheet would wait for it, and so would everything after
 * the script. So this one comes first, with the scripts of every page.
 *
 * The shell's own list, which the router reads, has the files of every page.
 */
export function landingFilesOnLandingPage(shell: string): string {
  const always: string[] = [];
  const landing: string[] = [];
  const list = shell.indexOf("$_TSR.router=");
  if (list < 0) throw new Error("The shell has no list of files");
  const html = shell.replace(
    /<link rel="(modulepreload|stylesheet)" href="(\/assets\/[\w.-]+)"[^>]*>/g,
    (link: string, rel: string, href: string) => {
      const everyPage = shell.includes(JSON.stringify(href), list);
      if (rel === "modulepreload") {
        (everyPage ? always : landing).push(link);
        return "";
      }
      if (everyPage) return link;
      // The attribute has to match how Vite asks for it, or it loads twice.
      landing.push(
        `<link rel="preload" as="style" crossorigin="" href="${href}"/>`
      );
      return "";
    }
  );
  const start = /<head>(?:<meta charSet="utf-8"\/>)?/i;
  if (!landing.length || !always.length || !start.test(html))
    throw new Error("The shell does not name its files as expected");
  return html.replace(
    start,
    (head) => head + always.join("") + onLandingPage(landing.join(""))
  );
}

function onLandingPage(links: string): string {
  return `<script>if(location.pathname==="/")document.currentScript.insertAdjacentHTML("afterend",${JSON.stringify(links)});document.currentScript.remove()</script>`;
}
