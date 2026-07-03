import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import type { AppSettings, NetworkInterface } from "../types.ts";

/** Transport settings (rate, interface). Changes apply on next engine start. */
export function useSettings() {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [interfaces, setInterfaces] = useState<NetworkInterface[]>([]);

  useEffect(() => {
    invoke<AppSettings>("get_settings").then(setSettings).catch(console.error);
    invoke<NetworkInterface[]>("list_interfaces").then(setInterfaces).catch(console.error);
  }, []);

  const setDataRate = useCallback(async (rateHz: number) => {
    setSettings((s) => (s ? { ...s, dataRateHz: rateHz } : s));
    try {
      await invoke("set_data_rate", { rateHz });
    } catch (e) {
      console.error(e);
    }
  }, []);

  const setInterface = useCallback(async (ip: string | null) => {
    setSettings((s) => (s ? { ...s, interfaceIp: ip } : s));
    try {
      await invoke("set_interface", { ip });
    } catch (e) {
      console.error(e);
    }
  }, []);

  return { settings, interfaces, setDataRate, setInterface };
}
