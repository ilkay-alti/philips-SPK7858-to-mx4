export const ICON_OPTIONS = [
  "copy",
  "clipboard",
  "camera",
  "terminal",
  "volume-up",
  "volume-down",
  "play",
  "window",
  "workspace",
  "back",
  "forward",
  "bolt",
] as const;

interface RingIconProps {
  name: string;
  x: number;
  y: number;
  size?: number;
  color?: string;
}

export function RingSvgIcon({ name, x, y, size = 18, color = "currentColor" }: RingIconProps) {
  const half = size / 2;
  const common = {
    fill: "none",
    stroke: color,
    strokeWidth: 1.85,
    strokeLinecap: "round" as const,
    strokeLinejoin: "round" as const,
  };

  let paths: React.ReactNode;
  switch (name.toLowerCase()) {
    case "copy":
      paths = (
        <>
          <rect x="9" y="9" width="11" height="11" rx="2" {...common} />
          <path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1" {...common} />
        </>
      );
      break;
    case "clipboard":
      paths = (
        <>
          <rect x="8" y="2" width="8" height="4" rx="1" {...common} />
          <path
            d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"
            {...common}
          />
        </>
      );
      break;
    case "camera":
      paths = (
        <>
          <path
            d="M23 19a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4l2-3h6l2 3h4a2 2 0 0 1 2 2z"
            {...common}
          />
          <circle cx="12" cy="13" r="4" {...common} />
        </>
      );
      break;
    case "terminal":
      paths = (
        <>
          <polyline points="4 17 10 11 4 5" {...common} />
          <line x1="12" y1="19" x2="20" y2="19" {...common} />
        </>
      );
      break;
    case "volume-up":
      paths = (
        <>
          <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5" {...common} />
          <path d="M15.5 8.5a5 5 0 0 1 0 7" {...common} />
          <path d="M19 5a9 9 0 0 1 0 14" {...common} />
        </>
      );
      break;
    case "volume-down":
      paths = (
        <>
          <polygon points="11 5 6 9 2 9 2 15 6 15 11 19 11 5" {...common} />
          <path d="M15.5 8.5a5 5 0 0 1 0 7" {...common} />
        </>
      );
      break;
    case "play":
      paths = <polygon points="6 3 20 12 6 21 6 3" {...common} />;
      break;
    case "window":
      paths = (
        <>
          <rect x="3" y="4" width="18" height="16" rx="2" {...common} />
          <line x1="3" y1="9" x2="21" y2="9" {...common} />
        </>
      );
      break;
    case "workspace":
      paths = (
        <>
          <rect x="3" y="3" width="7" height="7" rx="1" {...common} />
          <rect x="14" y="3" width="7" height="7" rx="1" {...common} />
          <rect x="3" y="14" width="7" height="7" rx="1" {...common} />
          <rect x="14" y="14" width="7" height="7" rx="1" {...common} />
        </>
      );
      break;
    case "back":
      paths = (
        <>
          <line x1="19" y1="12" x2="5" y2="12" {...common} />
          <polyline points="12 19 5 12 12 5" {...common} />
        </>
      );
      break;
    case "forward":
      paths = (
        <>
          <line x1="5" y1="12" x2="19" y2="12" {...common} />
          <polyline points="12 5 19 12 12 19" {...common} />
        </>
      );
      break;
    default:
      paths = <polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2" {...common} />;
      break;
  }

  return (
    <svg
      x={x - half}
      y={y - half}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      overflow="visible"
    >
      {paths}
    </svg>
  );
}
