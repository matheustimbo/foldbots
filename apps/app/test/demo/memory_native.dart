import 'dart:io';

/// What the process holds of the computer's memory.
int? residentBytes() => ProcessInfo.currentRss;
