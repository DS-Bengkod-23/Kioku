// Kio, maskot Kioku: teman rapat yang cerdas, ramah, dan selalu siap membantu.
// Ilustrasi SVG datar sederhana — bisa diganti ilustrasi final dari desainer nanti
// tanpa mengubah pemanggilnya.

export type KioExpression = "fokus" | "senang" | "mempertimbangkan";

interface Props {
  expression?: KioExpression;
  size?: number;
  className?: string;
}

const LABEL: Record<KioExpression, string> = {
  fokus: "Kio sedang fokus",
  senang: "Kio sedang senang",
  mempertimbangkan: "Kio sedang mempertimbangkan",
};

export default function KioAvatar({ expression = "senang", size = 120, className }: Props) {
  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 120 120"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      role="img"
      aria-label={LABEL[expression]}
      className={className}
    >
      {/* Daun di kepala */}
      <ellipse cx="54" cy="16" rx="6" ry="11" transform="rotate(-30 54 16)" fill="#E5DCCB" />
      <ellipse cx="66" cy="15" rx="6" ry="12" transform="rotate(28 66 15)" fill="#3D5A80" />

      {/* Badan + syal */}
      <rect x="38" y="82" width="44" height="32" rx="16" fill="#FFFFFF" stroke="#E4DED3" strokeWidth="2" />
      <path d="M36 86 C 50 94, 70 94, 84 86 L 84 92 C 70 100, 50 100, 36 92 Z" fill="#3D5A80" />
      <path d="M72 94 L 84 110 L 76 110 L 66 96 Z" fill="#1F2A44" />

      {/* Bando headphone */}
      <path d="M18 58 A 42 40 0 0 1 102 58" stroke="#3D5A80" strokeWidth="6" strokeLinecap="round" />

      {/* Kepala */}
      <rect x="22" y="22" width="76" height="64" rx="30" fill="#FFFFFF" stroke="#E4DED3" strokeWidth="2" />
      {/* Visor */}
      <rect x="30" y="34" width="60" height="38" rx="19" fill="#141B2D" />

      {/* Mata sesuai ekspresi */}
      {expression === "mempertimbangkan" ? (
        <>
          <path d="M42 57 Q 48 49 54 57" stroke="#FFFFFF" strokeWidth="4" strokeLinecap="round" />
          <path d="M76 49 L 67 54 L 76 59" stroke="#FFFFFF" strokeWidth="4" strokeLinecap="round" strokeLinejoin="round" />
        </>
      ) : (
        <>
          <path d="M42 57 Q 48 49 54 57" stroke="#FFFFFF" strokeWidth="4" strokeLinecap="round" />
          <path d="M66 57 Q 72 49 78 57" stroke="#FFFFFF" strokeWidth="4" strokeLinecap="round" />
        </>
      )}

      {/* Earcup dengan huruf K */}
      <circle cx="18" cy="62" r="11" fill="#3D5A80" />
      <circle cx="102" cy="62" r="11" fill="#3D5A80" />
      <text x="102" y="67" textAnchor="middle" fontSize="13" fontWeight="800" fill="#FFFFFF" fontFamily="system-ui, sans-serif">K</text>

      {/* Aksesori sesuai ekspresi */}
      {expression === "fokus" && (
        <>
          <path d="M14 88 L 50 84 L 46 108 L 10 112 Z" fill="#1F2A44" />
          <text x="30" y="102" textAnchor="middle" fontSize="11" fontWeight="800" fill="#E5DCCB" fontFamily="system-ui, sans-serif">K</text>
          <path d="M8 26 L 14 32 M 16 20 L 19 28 M 26 18 L 26 26" stroke="#E46A50" strokeWidth="3" strokeLinecap="round" />
        </>
      )}
      {expression === "senang" && (
        <path
          d="M17 30 C 17 25 23 23 25 28 C 27 23 33 25 33 30 C 33 35 25 39 25 41 C 25 39 17 35 17 30 Z"
          fill="#E46A50"
        />
      )}
      {expression === "mempertimbangkan" && (
        <text x="108" y="30" textAnchor="middle" fontSize="24" fontWeight="800" fill="#3D5A80" fontFamily="system-ui, sans-serif">?</text>
      )}
    </svg>
  );
}
