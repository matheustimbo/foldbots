/// Where the service is, from the first of [configured] that says something: a WebSocket address,
/// or an address or a path on [page]'s own host, which takes the page's security with it. Null when
/// none does, or when it is not an address a socket opens.
Uri? serviceAddress(Iterable<String?> configured, Uri page) {
  final chosen = configured
      .map((c) => c?.trim() ?? '')
      .where((c) => c.isNotEmpty)
      .firstOrNull;
  final given = chosen == null ? null : Uri.tryParse(chosen);
  if (given == null) return null;
  final url = page.resolveUri(given).removeFragment();
  final scheme = switch (url.scheme) {
    'http' || 'ws' => 'ws',
    'https' || 'wss' => 'wss',
    _ => null,
  };
  return scheme == null || url.host.isEmpty
      ? null
      : url.replace(scheme: scheme);
}

/// The socket's address as the one its HTTP questions go to.
Uri httpOf(Uri service) => switch (service.scheme) {
  'ws' => service.replace(scheme: 'http'),
  'wss' => service.replace(scheme: 'https'),
  _ => service,
};
