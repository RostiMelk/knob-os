import type { AppManifest } from "./apps";

export function AppIcon({ app, size = 60 }: { app: AppManifest; size?: number }) {
  return <img className="app-icon" src={app.icon} width={size} height={size} alt="" />;
}
