// Kioku Mark: huruf K yang tebal, dibentuk dari lembaran (catatan) yang terlipat
// dan menyatu jadi satu alur, dengan bintang sebagai insight/hal penting.
//
//  - Batang     : identitas K, fondasi catatan.
//  - Lipatan    : lengan atas berupa lembaran yang terlipat di atas batang
//                 (catatan, ringkasan, memori). Segitiga gelap = sisi lipatan.
//  - Kaki       : alur yang berlanjut ke tindak lanjut.
//  - Bintang    : insight, keputusan penting.
//
// Komponen tanpa hook, jadi bisa dipakai di server component. `idPrefix` dipakai
// untuk id gradien SVG — beri nilai berbeda kalau dua mark dengan `tone` berbeda
// tampil di halaman yang sama.

export const KIOKU_COLORS = {
  primary: "#1F2A44",    // tinta (brand-900)
  secondary: "#3D5A80",  // brand-600
  accent: "#D9472B",     // merah cap (seal-500)
  background: "#F6F1E7", // kertas (paper)
  surface: "#FFFDF8",
  sheet: "#E5DCCB",      // lembaran kertas (sisi terang lipatan)
  star: "#D9472B",       // bintang = cap merah
} as const;

interface Props {
  size?: number;
  // "color" untuk latar terang, "light" untuk latar gelap (mis. ikon aplikasi ungu tua).
  tone?: "color" | "light";
  // Bintang berwarna emas (default) atau warna lain (mis. ungu di latar terang).
  starColor?: string;
  idPrefix?: string;
  className?: string;
  title?: string;
}

// Sudut bidang dibulatkan dengan stroke berwarna sama + linejoin round.
const ROUND = { strokeWidth: 8, strokeLinejoin: "round" as const };

export default function KiokuMark({
  size = 48,
  tone = "color",
  starColor = KIOKU_COLORS.star,
  idPrefix = "km",
  className,
  title = "Kioku",
}: Props) {
  const light = tone === "light";
  const stem = light ? ["#91A9C9", "#DCE4EF"] : [KIOKU_COLORS.primary, KIOKU_COLORS.secondary];
  const leg = light ? ["#BACAE0", "#6886AE"] : [KIOKU_COLORS.secondary, KIOKU_COLORS.primary];
  const sheet = light ? ["#FFFFFF", KIOKU_COLORS.sheet] : ["#FFFDF8", KIOKU_COLORS.sheet];
  const crease = light ? "#283B57" : "#141B2D";
  const id = (n: string) => `${idPrefix}-${tone}-${n}`;
  const paint = (n: string) => ({ fill: `url(#${id(n)})`, stroke: `url(#${id(n)})`, ...ROUND });

  return (
    <svg
      width={size}
      height={size}
      viewBox="0 0 120 120"
      fill="none"
      xmlns="http://www.w3.org/2000/svg"
      role="img"
      aria-label={title}
      className={className}
    >
      <defs>
        <linearGradient id={id("stem")} x1="20" y1="108" x2="56" y2="12" gradientUnits="userSpaceOnUse">
          <stop offset="0" stopColor={stem[0]} />
          <stop offset="1" stopColor={stem[1]} />
        </linearGradient>
        <linearGradient id={id("leg")} x1="50" y1="56" x2="104" y2="104" gradientUnits="userSpaceOnUse">
          <stop offset="0" stopColor={leg[0]} />
          <stop offset="1" stopColor={leg[1]} />
        </linearGradient>
        <linearGradient id={id("sheet")} x1="38" y1="74" x2="96" y2="18" gradientUnits="userSpaceOnUse">
          <stop offset="0" stopColor={sheet[0]} />
          <stop offset="1" stopColor={sheet[1]} />
        </linearGradient>
      </defs>

      {/* Batang K */}
      <path d="M20 16 H52 V104 H20 Z" {...paint("stem")} />
      {/* Kaki K: alur ke tindak lanjut */}
      <path d="M50 70 L80 42 L108 90 L86 106 Z" {...paint("leg")} />
      {/* Sisi lipatan: bagian lembaran yang terselip di belakang batang */}
      <path d="M36 60 L56 80 L36 82 Z" fill={crease} stroke={crease} {...ROUND} opacity="0.55" />
      {/* Lembaran terlipat: lengan atas K */}
      <path d="M36 60 L78 18 L100 40 L56 80 Z" {...paint("sheet")} />
      {/* Bintang: insight / hal penting */}
      <path
        d="M104 4 C 105.4 10.6 107.4 12.6 114 14 C 107.4 15.4 105.4 17.4 104 24 C 102.6 17.4 100.6 15.4 94 14 C 100.6 12.6 102.6 10.6 104 4 Z"
        fill={starColor}
      />
    </svg>
  );
}
