// Optional. Runs in a sandbox: it cannot reach your account.
hrm.onReading((reading) => {
  // reading has bpm, zone, zone_name, percent, min, avg, max and alert.
});

hrm.onOffline(() => {
  // No recent reading.
});
