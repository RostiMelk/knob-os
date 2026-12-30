import type { AppManifest } from "./apps";

export function AppIcon({ app }: { app: AppManifest }) {
  return <img className="app-icon" src={app.icon} width={44} height={44} alt="" />;
}
