<!-- Altrbox logo. Geometry copied verbatim from brand/logos/svg: do not edit the paths. -->
<script lang="ts">
  interface Props {
    /** Symbol and wordmark (at least 120 px wide), or the symbol alone. */
    kind?: "lockup" | "symbol";
    /** `ink`: on Ink (lime and chalk). `mono`: ink on light, chalk on dark. */
    variant?: "ink" | "mono";
    /** Hidden from assistive technology. */
    decorative?: boolean;
    width: number;
  }
  let { kind = "lockup", variant = "ink", decorative = false, width }: Props = $props();
</script>

<svg
  class={[kind, variant]} viewBox={kind === "lockup" ? "0 0 556 128" : "0 0 329 255"} {width}
  role={decorative ? undefined : "img"} aria-label={decorative ? undefined : "Altrbox"} aria-hidden={decorative ? "true" : undefined}
>
  <g class="symbol-paths" transform={kind === "lockup" ? "translate(10 13) scale(0.44)" : "translate(12 12) scale(1)"}>
    <path d="M 92,72 L 154,12 Q 166,0 179,0 H 294 Q 305,0 305,10 Q 305,15 299,21 L 245,76 Q 238,83 226,83 H 101 Q 84,83 92,72 Z"/>
    <path d="M 0,121 Q 0,114 8,107 L 70,57 Q 78,51 87,51 H 104 L 89,65 H 84 Q 80,65 75,69 L 27,112 Q 22,117 29,117 H 186 Q 195,117 203,111 L 230,91 Q 242,82 242,95 V 123 Q 242,130 234,137 L 208,159 Q 199,166 188,166 H 15 Q 0,166 0,152 Z"/>
    <path d="M 0,186 Q 0,181 8,181 H 188 Q 199,181 208,174 L 230,157 Q 242,148 242,161 V 189 Q 242,197 234,204 L 208,225 Q 199,231 188,231 H 15 Q 0,231 0,216 Z"/>
  </g>
  {#if kind === "lockup"}
    <g class="wordmark-paths" transform="translate(160 101) scale(0.056 -0.056)">
      <path transform="translate(0.000 0)" d="M40 0 494 1440H847L1301 0H1053L641 1292H695L288 0ZM293 312V537H1049V312Z"/>
      <path transform="translate(1293.000 0)" d="M160 0V1470H401V0Z"/>
      <path transform="translate(1806.000 0)" d="M773 0Q666 -20 563.5 -17.5Q461 -15 380.0 20.5Q299 56 257 133Q220 203 218.0 276.0Q216 349 216 441V1380H456V455Q456 390 457.5 341.0Q459 292 478 261Q514 201 593.0 194.0Q672 187 773 202ZM20 891V1080H773V891Z"/>
      <path transform="translate(2624.000 0)" d="M140 0V1080H353V817L327 851Q347 905 380.5 949.5Q414 994 461 1023Q501 1050 549.5 1065.5Q598 1081 649.0 1084.5Q700 1088 748 1080V855Q700 869 637.5 864.0Q575 859 525 829Q475 802 443.5 760.0Q412 718 397.0 664.5Q382 611 382 549V0Z"/>
      <path transform="translate(3374.000 0)" d="M659 -30Q501 -30 394.0 45.0Q287 120 233.0 249.5Q179 379 179 540Q179 703 233.0 832.0Q287 961 391.5 1035.5Q496 1110 650 1110Q803 1110 915.5 1035.5Q1028 961 1090.0 832.5Q1152 704 1152 540Q1152 378 1091.0 249.0Q1030 120 919.0 45.0Q808 -30 659 -30ZM138 0V1440H381V758H351V0ZM622 186Q716 186 777.0 233.0Q838 280 867.5 360.5Q897 441 897 540Q897 638 867.0 718.5Q837 799 774.0 846.5Q711 894 614 894Q522 894 464.0 849.5Q406 805 378.5 725.5Q351 646 351 540Q351 435 378.5 355.0Q406 275 465.5 230.5Q525 186 622 186Z"/>
      <path transform="translate(4558.000 0)" d="M617 -30Q455 -30 334.0 43.0Q213 116 146.5 244.5Q80 373 80 540Q80 710 148.0 838.0Q216 966 337.0 1038.0Q458 1110 617 1110Q780 1110 901.0 1037.0Q1022 964 1089.0 835.5Q1156 707 1156 540Q1156 372 1088.5 243.5Q1021 115 900.0 42.5Q779 -30 617 -30ZM617 196Q761 196 831.0 292.0Q901 388 901 540Q901 697 830.0 790.5Q759 884 617 884Q520 884 457.5 840.5Q395 797 365.0 719.5Q335 642 335 540Q335 383 406.5 289.5Q478 196 617 196Z"/>
      <path transform="translate(5746.000 0)" d="M20 0 415 546 28 1080H312L555 735L794 1080H1078L691 546L1088 0H804L555 357L304 0Z"/>
    </g>
  {/if}
</svg>

<style>
  svg { flex: none; display: block; height: auto; }
  .ink .symbol-paths { fill: var(--lime); }
  .ink .wordmark-paths { fill: var(--chalk); }
  .mono { fill: light-dark(var(--ink), var(--chalk)); }
</style>
