// 618wow's CurseForge proxy: the app asks it what it would ask
// www.curseforge.com/api/v1 (the JSON CurseForge's own pages read, no API
// key). Only the paths and query parameters the app uses pass; answers are
// cached at Cloudflare's edge, and a download is answered with the
// redirect to CurseForge's CDN, so no zip goes through the worker.

const ORIGIN = "https://www.curseforge.com/api/v1";

/** The paths the app asks for, each with how long its answer is cached (s). */
const ROUTES = [
  [/^\/mods\/\d+\/files$/, 600],
  [/^\/mods\/\d+\/dependencies$/, 3600],
  [/^\/mods\/\d+\/dependents$/, 3600],
  [/^\/mods\/\d+\/files\/\d+\/change-log$/, 86400],
  [/^\/mods\/\d+\/files\/\d+\/download$/, 0],
];

/** The query parameters passed on; the rest are dropped. */
const PARAMS = new Set(["gameFlavorId", "pageSize", "pageIndex", "page", "sort", "sortDescending", "removeAlphas"]);

const HEADERS = { accept: "application/json", "user-agent": "618wow-proxy" };

export default {
  async fetch(request) {
    if (request.method !== "GET") {
      return new Response("Method not allowed.", { status: 405, headers: { allow: "GET" } });
    }
    const asked = new URL(request.url);
    const route = ROUTES.find(([path]) => path.test(asked.pathname));
    if (!route) {
      return new Response("Not found.", { status: 404 });
    }
    const target = new URL(ORIGIN + asked.pathname);
    for (const [name, value] of asked.searchParams) {
      if (PARAMS.has(name)) target.searchParams.set(name, value);
    }
    const ttl = route[1];
    if (ttl === 0) {
      return download(target);
    }
    const answer = await fetch(target, {
      headers: HEADERS,
      cf: { cacheEverything: true, cacheTtlByStatus: { "200-299": ttl, "300-599": 0 } },
    });
    return new Response(answer.body, {
      status: answer.status,
      headers: {
        "content-type": answer.headers.get("content-type") ?? "application/json",
        "cache-control": answer.ok ? `public, max-age=${ttl}` : "no-store",
      },
    });
  },
};

/** CurseForge's redirect for a file, passed on: the app follows it to the CDN. */
async function download(target) {
  const answer = await fetch(target, { headers: HEADERS, redirect: "manual" });
  const location = answer.headers.get("location");
  if (answer.status >= 300 && answer.status < 400 && location) {
    return Response.redirect(location, 302);
  }
  return new Response(answer.body, { status: answer.status, headers: { "cache-control": "no-store" } });
}
