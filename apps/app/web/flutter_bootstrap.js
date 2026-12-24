// How the page starts the app. `flutter build web` fills in the two names in braces.
{{flutter_js}}
{{flutter_build_config}}
_flutter.loader.load({
  config: {
    // A letter that the app's own fonts do not have: the engine asks here for a font that does, and never
    // the servers of a third party, which it does when this is left out. The folder has none yet, so such
    // a letter shows as a box (docs/flutter-app.md, "Letters the fonts do not have").
    fontFallbackBaseUrl: "fallback-fonts/",
    // The engine's own styles, without which the fields it hides show their own cursor and hint. The service's
    // policy takes no other.
    nonce: document.querySelector('meta[name="foldbots-nonce"]')?.content || undefined,
    // A part that is fetched late may be asked of a service that has a newer build by then, under the same name.
    // Two builds must not run as one, so a part of another is taken for one that did not come. The service's tag
    // begins with the SHA-256 of the file. A tag of any other form is a proxy's own, and says nothing of the build.
    wasmDeferredModulesLoader: (names, instantiate) =>
      Promise.all(
        names.map(async (name) => {
          const part = await fetch(name);
          const sum = part.headers.get("etag")?.match(/^(?:W\/)?"([0-9a-f]{64})(?:-\w+)?"$/)?.[1];
          if (!part.ok || (sum !== undefined && sum !== _flutter.buildConfig.wasmHashes[name])) throw new Error(`${name} is not of this version`);
          return instantiate(name, part);
        }),
      ),
  },
});
