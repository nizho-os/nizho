// Tells Firefox to read nizho.cfg (system/firefox-nizho.cfg) at every start.
pref("general.config.filename", "nizho.cfg");
pref("general.config.obscure_value", 0);
// Lets nizho.cfg only read and set preferences. Without this line that holds in release and beta builds only.
pref("general.config.sandbox_enabled", true);
