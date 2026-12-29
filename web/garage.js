const CELL_PX = 20;
const STORAGE_KEY = "i82_custom_variants_v1";

const VERIFIED_GRID_PLATE_RIMS = new Set([
  "sgrsmhd1.rim",
  "sgrsmrf1.rim",
  "sgrsmbm1.rim",
  "sgrmdhd1.rim",
  "sgrmdrf1.rim",
  "sgrmdbm1.rim",
  "sgrlghd1.rim",
  "sgrlgrf1.rim",
  "sgrlgbm1.rim",
  "sgrlgtr1.rim",
  "sgrlgin2.rim",
  "sgrlgin4.rim",
  "sgrtkhd1.rim",
  "sgrtkrf1.rim",
  "sgrtkbm1.rim",
  "sgrtktr1.rim",
  "svcgrbm1.rim",
  "svcgrhd1.rim",
  "svcgrrf1.rim",
  "svcgrtr1.rim",
  "svcgric.rim",
  "svcgric0.rim",
  "svcgric1.rim",
  "svcgric2.rim",
  "svcgric3.rim",
  "svcgric4.rim",
  "svcgric5.rim",
  "cftbik01.rim",
  "cftbik02.rim",
]);

// Cut 1999 Motorcycle weapon grid reconstructed from ui565.zfs cftbik01.rim (2x3)
// & cftbik02.rim (2x2) + i82.ldl motorcycletab.
const CUT_MOTORCYCLE_GRID_DEF = {
  class: "Bike",
  spaces: [
    {
      name: "FrontSpace",
      x: 438,
      y: 120,
      width: 2,
      height: 3,
      mask: 0xfc000000 >>> 0,
      max_cell: 6,
      turreted: false,
      filename: "cftbik01.rim",
    },
    {
      name: "IntSpace1",
      x: 438,
      y: 242,
      width: 2,
      height: 2,
      mask: 0xf0000000 >>> 0,
      max_cell: 4,
      turreted: false,
      filename: "svcgric4.rim",
    },
    {
      name: "RearSpace1",
      x: 438,
      y: 344,
      width: 2,
      height: 2,
      mask: 0xf0000000 >>> 0,
      max_cell: 4,
      turreted: false,
      filename: "cftbik02.rim",
    },
  ],
};

function resolveGridPlateRim(car, sp, lockedCount = 0) {
  const spaceKey = String(sp?.name || "").toLowerCase();
  if (spaceKey.startsWith("intspace")) {
    let validCells = 0;
    for (let r = 0; r < sp.height; r++) {
      for (let c = 0; c < sp.width; c++) {
        if (maskBit(sp.mask, sp.width, c, r)) validCells++;
      }
    }
    const maxOpen = sp.max_cell > 0 ? Math.min(sp.max_cell, validCells) : validCells;
    const openCells = Math.max(0, Math.min(4, maxOpen - lockedCount));
    const candidate = `svcgric${openCells}.rim`;
    if (VERIFIED_GRID_PLATE_RIMS.has(candidate)) return candidate;
  }

  const fromDef = String(sp?.filename || "")
    .trim()
    .toLowerCase()
    .replace(/\.(bmp|tga)$/i, ".rim");
  if (fromDef && VERIFIED_GRID_PLATE_RIMS.has(fromDef)) {
    return fromDef;
  }

  const gk = String(car?.grid_key || car?.class || "").toLowerCase();
  const prefix =
    gk === "small" ? "sgrsm" : gk === "medium" ? "sgrmd" : gk === "other" ? "sgrtk" : "sgrlg";
  const suffix =
    spaceKey === "frontspace"
      ? "hd1.rim"
      : spaceKey === "roofspace"
        ? "rf1.rim"
        : spaceKey === "rearspace2"
          ? "tr1.rim"
          : spaceKey === "rearspace1"
            ? "bm1.rim"
            : "";
  const fallback = suffix ? `${prefix}${suffix}` : "";
  if (VERIFIED_GRID_PLATE_RIMS.has(fallback)) return fallback;
  if (spaceKey === "frontspace") return "svcgrhd1.rim";
  if (spaceKey === "roofspace") return "svcgrrf1.rim";
  if (spaceKey === "rearspace2") return "svcgrtr1.rim";
  if (spaceKey === "rearspace1") return "svcgrbm1.rim";
  return "";
}

const RESTRICT_FLAG_LABELS = {
  no_weapons: "No Weapons",
  no_specials: "No Specials",
  no_armor: "No Armor",
  no_shields: "No Shields",
  no_slug: "No Slug Throwers",
  no_flame_mortar: "No Flame/Mortars",
  no_lasers: "No Energy Weapons",
  no_energy_weapons: "No Energy Weapons",
  no_mortars: "No Mortars",
  no_liquid_throwers: "No Liquid Throwers",
  no_missiles: "No Missiles",
  no_bumpers: "No Bumpers",
  no_droppers: "No Droppers",
};

function formatRestrictFlag(flag) {
  const key = String(flag || "").trim().toLowerCase();
  return (
    RESTRICT_FLAG_LABELS[key] ||
    key.replace(/_/g, " ").replace(/\b\w/g, (c) => c.toUpperCase())
  );
}

function normalizeWeightClass(value) {
  const low = String(value || "").trim().toLowerCase();
  if (low === "light" || low === "small" || low === "compact") return "light";
  if (low === "medium" || low === "mid-size") return "medium";
  if (low === "heavy" || low === "large" || low === "full-size") return "heavy";
  if (low === "other" || low === "bus" || low === "super_heavy" || low === "super-heavy") return "bus";
  return "";
}

function weightClassRank(cls) {
  if (cls === "light") return 1;
  if (cls === "medium") return 2;
  if (cls === "heavy") return 3;
  if (cls === "bus") return 4;
  return Infinity;
}

function weightClassLabel(cls) {
  if (cls === "light") return "Light";
  if (cls === "medium") return "Medium";
  if (cls === "heavy") return "Heavy";
  if (cls === "bus") return "Super-Heavy";
  return "Any";
}

function vehicleWeightClassInfo(car) {
  const cls = String(car?.class || "").trim().toLowerCase();
  const grid = String(car?.grid_key || "").trim().toLowerCase();
  if (cls === "small" || cls === "light" || cls === "compact" || grid === "small") {
    return { key: "light", rank: 1, label: "Light" };
  }
  if (cls === "medium" || cls === "mid-size" || grid === "medium") {
    return { key: "medium", rank: 2, label: "Medium" };
  }
  if (cls === "large" || cls === "heavy" || cls === "full-size" || grid === "large") {
    return { key: "heavy", rank: 3, label: "Heavy" };
  }
  return { key: "bus", rank: 4, label: "Super-Heavy" };
}

function partViolatesRestrictFlags(part, restrictFlags) {
  if (!part || !restrictFlags?.length) return null;
  const mp = String(part.mount_point || "").toLowerCase();
  const low = `${part.id || ""} ${part.name || ""} ${part.file_stem || ""}`.toLowerCase();
  for (const flag of restrictFlags) {
    if (flag === "no_specials") {
      if (part.item_type === 1 || mp === "special") return flag;
    } else if (flag === "no_missiles") {
      if (
        part.item_type === 0 &&
        (low.includes("missile") || low.includes("aim-nein") || low.includes("dr. radar"))
      ) {
        return flag;
      }
    } else if (flag === "no_droppers") {
      if (
        mp === "dropper" ||
        (part.item_type === 0 &&
          (low.includes("dropper") ||
            low.includes("fire_drop") ||
            low.includes("oil") ||
            low.includes("mine") ||
            low.includes("lava") ||
            low.includes("paint") ||
            low.includes("spray")))
      ) {
        return flag;
      }
    } else if (flag === "no_lasers" || flag === "no_energy_weapons") {
      if (
        part.item_type === 0 &&
        (low.includes("laser") || low.includes("uplink") || low.includes("l.a.r.s") || low.includes("lars"))
      ) {
        return flag;
      }
    } else if (flag === "no_mortars") {
      if (part.item_type === 0 && low.includes("mortar")) return flag;
    } else if (flag === "no_liquid_throwers") {
      if (part.item_type === 0 && (low.includes("flame") || low.includes("fire-fry") || low.includes("acid"))) return flag;
    } else if (flag === "no_weapons") {
      if (
        part.item_type === 0 &&
        mp !== "special" &&
        !low.includes("armor") &&
        !low.includes("shield") &&
        !low.includes("freshen")
      ) {
        return flag;
      }
    } else if (flag === "no_armor") {
      if (low.includes("armor") || low.includes("plate")) return flag;
    } else if (flag === "no_shields") {
      if (low.includes("shield") || low.includes("freshen")) return flag;
    } else if (flag === "no_slug") {
      if (
        part.item_type === 0 &&
        (low.includes("machine") ||
          low.includes("gatling") ||
          low.includes("cannon") ||
          low.includes("mg") ||
          low.includes("auto") ||
          low.includes("slug") ||
          low.includes("homekeeper") ||
          low.includes("karpoon"))
      ) {
        return flag;
      }
    } else if (flag === "no_flame_mortar") {
      if (part.item_type === 0 && (low.includes("flame") || low.includes("fire-fry") || low.includes("mortar"))) {
        return flag;
      }
    } else if (flag === "no_bumpers") {
      if (
        mp.includes("bumper") ||
        low.includes("bumper") ||
        low.includes("ram") ||
        low.includes("cutter") ||
        low.includes("carbide")
      ) {
        return flag;
      }
    }
  }
  return null;
}

export function maskBit(mask, width, col, row) {
  const shift = 31 - (row * width + col);
  if (shift < 0 || shift > 31) return false;
  return (((mask >>> 0) >>> shift) & 1) === 1;
}

function loadSavedVariants() {
  try {
    return JSON.parse(localStorage.getItem(STORAGE_KEY) || "[]");
  } catch {
    return [];
  }
}

function saveSavedVariants(list) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(list));
  } catch {}
}

function canonicalSpaceToVdfMount(spaceName, part) {
  const s = spaceName.toLowerCase();
  if (s === "frontspace") {
    return part.mount_point.toLowerCase() === "bumper" ? "Bumper" : "Front";
  }
  if (s === "roofspace") {
    return part.turreted || /^turreted_/i.test(part.id || "") ? "Top_Turret" : "Top";
  }
  if (s === "rearspace1") {
    return part.mount_point.toLowerCase() === "dropper" ? "Dropper1" : "Back1";
  }
  if (s === "rearspace2") {
    return part.mount_point.toLowerCase() === "dropper" ? "Dropper2" : "Back2";
  }
  return spaceName;
}

function vdfMountToSpaceName(mount, spaces) {
  const m = (mount || "").toLowerCase();
  const has = (n) => spaces.some((s) => s.name.toLowerCase() === n.toLowerCase());
  if (m === "front" || m === "bumper" || m === "frontspace") return "FrontSpace";
  if (m === "top" || m === "top_turret" || m === "roof" || m === "roofspace") return "RoofSpace";
  if (m === "back1" || m === "dropper1" || m === "back" || m === "rear" || m === "rearspace1") {
    return "RearSpace1";
  }
  if (m === "back2" || m === "dropper2" || m === "rearspace2") {
    return has("RearSpace2") ? "RearSpace2" : "RearSpace1";
  }
  if (m === "intspace1" || m === "internal1" || m === "internal") return "IntSpace1";
  if (m === "intspace2" || m === "internal2") return "IntSpace2";
  if (m === "intspace3" || m === "internal3") return "IntSpace3";
  return spaces[0]?.name || "FrontSpace";
}

function partAllowedInSpace(part, space) {
  const s = space.name.toLowerCase();
  const mp = (part.mount_point || "").toLowerCase();
  if (mp === "bumper") return s === "frontspace";
  if (mp === "dropper") return s === "rearspace1" || s === "rearspace2";
  if (part.turreted) return s === "roofspace" && Boolean(space.turreted);
  if (part.item_type === 2) {
    if (part.file_stem === "garmor") return true;
    return s.startsWith("intspace");
  }
  if (part.item_type === 1) {
    return s.startsWith("intspace") || s === "roofspace" || s === "frontspace" || s.startsWith("rearspace");
  }
  return s === "frontspace" || s === "roofspace" || s.startsWith("rearspace");
}

const LOST_VAULT_GARAGE_VEHICLES = [
  {
    vdf: "lostbike.vdf",
    name: "[LOST] Cut Motorcycle Prototype (cftbik01/02.rim)",
    class: "Lost",
    grid_key: "Bike",
    chassis: "cshiva.cdf",
    cost: 12500,
    weight_lb: 1150,
    armor: 6500,
    internal: 5500,
    engine_power: 420,
    engine_power_tiers: [420, 520, 610, 700],
    coef_drag: 6.0,
    snap_file: "shvsnap.rim",
    silhouette_file: "svcwcr01.rim",
    paints: ["cshiva.tga", "cshiv2.tga"],
    weapons: [],
    variants: [
      {
        vdf: "lostbike.vdf",
        variant_name: "Cut Bike Prototype",
        cost: 0,
        engine: 2,
        transmission: 2,
        suspension: 0,
        brakes: 0,
        paint: null,
        weapons: [
          { mount: "Front", name: "Light_Machine_Gun", x: 0, y: 0, extra_fields: [] },
          { mount: "Back1", name: "Rocket_Launcher", x: 0, y: 0, extra_fields: [] },
        ],
        specials: [{ mount: "Front", name: "NO2_Special_1", x: 0, y: 2, extra_fields: [] }],
        shields: [],
      },
    ],
  },
  {
    vdf: "ufogen01.vdf",
    name: "[LOST] Area 49 UFO",
    class: "Lost",
    grid_key: "Other",
    chassis: "cheliufo.cdf",
    cost: 82000,
    weight_lb: 4200,
    armor: 18000,
    internal: 12000,
    engine_power: 1200,
    engine_power_tiers: [1200, 1400, 1600, 1800],
    coef_drag: 4.0,
    snap_file: "cftbik01.rim",
    silhouette_file: "svcwcr04.rim",
    paints: [],
    weapons: [],
    variants: [
      {
        vdf: "ufogen01.vdf",
        variant_name: "1999 Disc Vault",
        cost: 0,
        engine: 2,
        transmission: 2,
        suspension: 2,
        brakes: 2,
        paint: null,
        weapons: [
          { mount: "Front", name: "Cutting_Laser", x: 0, y: 0, extra_fields: [] },
          { mount: "Top_Turret", name: "Turreted_Radar_Missile_Launcher", x: 0, y: 0, extra_fields: [] },
        ],
        specials: [{ mount: "Front", name: "NO2_Special_2", x: 2, y: 0, extra_fields: [] }],
        shields: [{ mount: "IntSpace1", name: "Electro_Shielding", x: 0, y: 0, extra_fields: [] }],
      },
    ],
  },
  {
    vdf: "helgen01.vdf",
    name: "[LOST] Attack Helicopter",
    class: "Lost",
    grid_key: "Other",
    chassis: "chelicop1.cdf",
    cost: 85000,
    weight_lb: 6800,
    armor: 20000,
    internal: 12000,
    engine_power: 1400,
    engine_power_tiers: [1400, 1550, 1700, 1900],
    coef_drag: 8.0,
    snap_file: "cftbik02.rim",
    silhouette_file: "svcwcr04.rim",
    paints: [],
    weapons: [],
    variants: [
      {
        vdf: "helgen01.vdf",
        variant_name: "1999 Disc Vault",
        cost: 0,
        engine: 2,
        transmission: 2,
        suspension: 2,
        brakes: 2,
        paint: null,
        weapons: [
          { mount: "Front", name: "Heavy_Machine_Gun", x: 0, y: 0, extra_fields: [] },
          { mount: "Top", name: "Rocket_Launcher", x: 0, y: 0, extra_fields: [] },
        ],
        specials: [{ mount: "Front", name: "NO2_Special_2", x: 2, y: 0, extra_fields: [] }],
        shields: [],
      },
    ],
  },
  {
    vdf: "rbtgen01.vdf",
    name: "[LOST] '82rina Giant Boss Robot",
    class: "Lost",
    grid_key: "Other",
    chassis: "crobot.cdf",
    cost: 99000,
    weight_lb: 42000,
    armor: 35000,
    internal: 22000,
    engine_power: 2200,
    engine_power_tiers: [2200, 2500, 2800, 3200],
    coef_drag: 40.0,
    snap_file: "cftbik01.rim",
    silhouette_file: "svcwcr04.rim",
    paints: [],
    weapons: [],
    variants: [
      {
        vdf: "rbtgen01.vdf",
        variant_name: "1999 Disc Vault",
        cost: 0,
        engine: 3,
        transmission: 3,
        suspension: 2,
        brakes: 2,
        paint: null,
        weapons: [
          { mount: "Front", name: "Cutting_Laser", x: 0, y: 0, extra_fields: [] },
          { mount: "Top", name: "Rocket_Launcher", x: 0, y: 0, extra_fields: [] },
          { mount: "Top", name: "Flame_Thrower", x: 2, y: 0, extra_fields: [] },
        ],
        specials: [],
        shields: [{ mount: "IntSpace1", name: "Flame_Shielding", x: 0, y: 0, extra_fields: [] }],
      },
    ],
  },
  {
    vdf: "t07rank.vdf",
    name: "[LOST] Rank's Drill Rig",
    class: "Lost",
    grid_key: "Other",
    chassis: "cxmindr2.cdf",
    cost: 76000,
    weight_lb: 28000,
    armor: 26000,
    internal: 16000,
    engine_power: 1600,
    engine_power_tiers: [1600, 1800, 2000, 2300],
    coef_drag: 120.0,
    snap_file: "bussnap.rim",
    silhouette_file: "svcwcr04.rim",
    paints: [],
    weapons: [],
    variants: [
      {
        vdf: "t07rank.vdf",
        variant_name: "1999 Disc Vault",
        cost: 0,
        engine: 2,
        transmission: 2,
        suspension: 2,
        brakes: 2,
        paint: null,
        weapons: [
          { mount: "Front", name: "Heavy_Machine_Gun", x: 0, y: 0, extra_fields: [] },
          { mount: "Top", name: "Mortar", x: 0, y: 0, extra_fields: [] },
        ],
        specials: [{ mount: "Front", name: "NO2_Special_2", x: 2, y: 0, extra_fields: [] }],
        shields: [],
      },
    ],
  },
  {
    vdf: "bnkgen01.vdf",
    name: "[LOST] Area 49 Armored Bunker",
    class: "Lost",
    grid_key: "Other",
    chassis: "aaebnkr1.cdf",
    cost: 68000,
    weight_lb: 48000,
    armor: 32000,
    internal: 20000,
    engine_power: 900,
    engine_power_tiers: [900, 1000, 1100, 1200],
    coef_drag: 200.0,
    snap_file: "cftbik02.rim",
    silhouette_file: "svcwcr04.rim",
    paints: [],
    weapons: [],
    variants: [
      {
        vdf: "bnkgen01.vdf",
        variant_name: "1999 Disc Vault",
        cost: 0,
        engine: 0,
        transmission: 0,
        suspension: 0,
        brakes: 0,
        paint: null,
        weapons: [
          { mount: "Top_Turret", name: "Turreted_Medium_Cannon", x: 0, y: 0, extra_fields: [] },
          { mount: "Front", name: "Heavy_Machine_Gun", x: 0, y: 0, extra_fields: [] },
        ],
        specials: [],
        shields: [],
      },
    ],
  },
  {
    vdf: "t24bnkr.vdf",
    name: "[LOST] Police Armored Bunker",
    class: "Lost",
    grid_key: "Other",
    chassis: "aaepbkr1.cdf",
    cost: 68000,
    weight_lb: 48000,
    armor: 32000,
    internal: 20000,
    engine_power: 900,
    engine_power_tiers: [900, 1000, 1100, 1200],
    coef_drag: 200.0,
    snap_file: "cftbik02.rim",
    silhouette_file: "svcwcr04.rim",
    paints: [],
    weapons: [],
    variants: [
      {
        vdf: "t24bnkr.vdf",
        variant_name: "1999 Disc Vault",
        cost: 0,
        engine: 0,
        transmission: 0,
        suspension: 0,
        brakes: 0,
        paint: null,
        weapons: [
          { mount: "Top_Turret", name: "Turreted_Heavy_Machine_Gun", x: 0, y: 0, extra_fields: [] },
          { mount: "Front", name: "Rocket_Launcher", x: 0, y: 0, extra_fields: [] },
        ],
        specials: [],
        shields: [],
      },
    ],
  },
  {
    vdf: "valon998.vdf",
    name: "[LOST] Family Tank (Unreferenced valon998.vdf)",
    class: "Lost",
    grid_key: "Large",
    chassis: "cfwagonn.cdf",
    cost: 95605,
    weight_lb: 22230,
    armor: 27000,
    internal: 12000,
    engine_power: 246,
    engine_power_tiers: [246, 300, 323, 380],
    coef_drag: 50.0,
    snap_file: "wgnsnap.rim",
    silhouette_file: "svcwcr01.rim",
    paints: ["cfwagon2.tga", "cfwagonn.tga"],
    weapons: [],
    variants: [
      {
        vdf: "valon998.vdf",
        variant_name: "Family Tank",
        cost: 95605,
        engine: 0,
        transmission: 0,
        suspension: 0,
        brakes: 0,
        paint: "cfwagon2.tga",
        weapons: [
          { mount: "Front", name: "Radar_Missile_Launcher", x: 1, y: 0, extra_fields: [] },
          { mount: "Top", name: "Mortar", x: 2, y: 1, extra_fields: [] },
        ],
        specials: [
          { mount: "Back1", name: "NO2_Special_1", x: 0, y: 0, extra_fields: [] },
          { mount: "Back1", name: "NO2_Special_1", x: 0, y: 1, extra_fields: [] },
          { mount: "Back1", name: "NO2_Special_1", x: 0, y: 2, extra_fields: [] },
          { mount: "Back2", name: "Chaff_Special_1", x: 0, y: 0, extra_fields: [] },
          { mount: "Back2", name: "Flare_Special_1", x: 0, y: 1, extra_fields: [] },
        ],
        shields: [
          { mount: "Front", name: "Armor", x: 0, y: 0, extra_fields: [] },
          { mount: "Front", name: "Armor", x: 0, y: 1, extra_fields: [] },
          { mount: "Front", name: "Armor", x: 4, y: 0, extra_fields: [] },
          { mount: "IntSpace1", name: "Radar_Missile_Shielding", x: 0, y: 0, extra_fields: [] },
          { mount: "IntSpace2", name: "Heat_Missile_Shielding", x: 0, y: 0, extra_fields: [] },
          { mount: "IntSpace3", name: "Armor", x: 0, y: 0, extra_fields: [] },
          { mount: "IntSpace3", name: "Armor", x: 1, y: 0, extra_fields: [] },
          { mount: "Back1", name: "Armor", x: 1, y: 3, extra_fields: [] },
          { mount: "Back2", name: "Armor", x: 0, y: 3, extra_fields: [] },
          { mount: "Back2", name: "Armor", x: 0, y: 2, extra_fields: [] },
        ],
      },
    ],
  },
  {
    vdf: "val_x999.vdf",
    name: "[LOST] Oiler (Unreferenced val_x999.vdf)",
    class: "Lost",
    grid_key: "Large",
    chassis: "colightn.cdf",
    cost: 32920,
    weight_lb: 12000,
    armor: 15500,
    internal: 10000,
    engine_power: 380,
    engine_power_tiers: [246, 300, 323, 380],
    coef_drag: 10.0,
    snap_file: "litsnap.rim",
    silhouette_file: "svcwcr01.rim",
    paints: ["colightn.tga", "coligh2.tga"],
    weapons: [],
    variants: [
      {
        vdf: "val_x999.vdf",
        variant_name: "Oiler",
        cost: 32920,
        engine: 3,
        transmission: 3,
        suspension: 0,
        brakes: 0,
        paint: "colightn.tga",
        weapons: [
          { mount: "Bumper", name: "Carbide_Cutters", x: 0, y: 0, extra_fields: [] },
          { mount: "Front", name: "Light_Machine_Gun", x: 2, y: 1, extra_fields: [] },
          { mount: "Dropper1", name: "Oil_Dropper", x: 0, y: 0, extra_fields: [] },
          { mount: "Dropper2", name: "Oil_Dropper", x: 1, y: 0, extra_fields: [] },
        ],
        specials: [
          { mount: "Top", name: "NO2_Special_1", x: 0, y: 1, extra_fields: [] },
          { mount: "Top", name: "NO2_Special_1", x: 2, y: 1, extra_fields: [] },
          { mount: "Top", name: "Chaff_Special_1", x: 0, y: 2, extra_fields: [] },
          { mount: "Top", name: "Flare_Special_1", x: 2, y: 2, extra_fields: [] },
          { mount: "Top", name: "Fire-X_Special_1", x: 2, y: 3, extra_fields: [] },
          { mount: "Back2", name: "Fire-X_Special_2", x: 0, y: 0, extra_fields: [] },
        ],
        shields: [
          { mount: "Top", name: "Armor", x: 1, y: 3, extra_fields: [] },
          { mount: "IntSpace1", name: "Heat_Missile_Shielding", x: 0, y: 0, extra_fields: [] },
          { mount: "Back2", name: "Armor", x: 0, y: 2, extra_fields: [] },
        ],
      },
    ],
  },
  {
    vdf: "valle999.vdf",
    name: "[LOST] US Army (Unreferenced valle999.vdf)",
    class: "Lost",
    grid_key: "Large",
    chassis: "cfdclydn.cdf",
    cost: 19745,
    weight_lb: 14100,
    armor: 15500,
    internal: 10000,
    engine_power: 380,
    engine_power_tiers: [246, 300, 323, 380],
    coef_drag: 10.0,
    snap_file: "clysnap.rim",
    silhouette_file: "svcwcr01.rim",
    paints: ["cfdclyd2.tga", "cfdclydn.tga"],
    weapons: [],
    variants: [
      {
        vdf: "valle999.vdf",
        variant_name: "US Army",
        cost: 19745,
        engine: 3,
        transmission: 1,
        suspension: 1,
        brakes: 1,
        paint: "cfdclyd2.tga",
        weapons: [
          { mount: "Front", name: "IR_Missile_Launcher", x: 2, y: 0, extra_fields: [] },
          { mount: "Top", name: "Heavy_Machine_Gun", x: 2, y: 1, extra_fields: [] },
          { mount: "Top", name: "Light_Machine_Gun", x: 0, y: 1, extra_fields: [] },
        ],
        specials: [],
        shields: [
          { mount: "IntSpace1", name: "Flame_Shielding", x: 0, y: 0, extra_fields: [] },
          { mount: "Back2", name: "Armor", x: 0, y: 0, extra_fields: [] },
          { mount: "Back2", name: "Armor", x: 1, y: 0, extra_fields: [] },
        ],
      },
    ],
  },
];

// Cut 1999 Garage arsenal items whose authentic RGB565 .rim icons shipped inside
// Data/Shell/ui565.zfs (and wacidthr.wav / pfx_acid.tga / pfx_boil.tga / G_alacid),
// strictly gated behind Lost Features mode so stock play stays 1:1 retail.
const LOST_VAULT_GARAGE_PARTS = [
  {
    id: "Acid_Thrower",
    file_stem: "gacthro",
    name: "[LOST] Acid Thrower (gacthro.rim)",
    manuf: "1999 Disc Vault",
    description:
      "Cut corrosive liquid projector recovered from ui565.zfs (gacthro.rim 3x3), wav.zfs (wacidthr.wav), and tga.zfs (pfx_acid.tga / pfx_boil.tga). Coats targets in persistent acid corrosion that lights the cvpitdef G_alacid warning lamp.",
    kind: "Weapon_Name",
    mount_point: "Weapon",
    width: 3,
    height: 3,
    mask: 0xff800000 >>> 0,
    item_type: 0,
    turreted: false,
    sprite_file: "gacthro.rim",
    image_width: 67,
    image_height: 67,
    damage: 1450,
    ammo: 18,
    armor_points: 0,
    cost: 4295,
    weight: 1100,
    is_lost: true,
  },
  {
    id: "Turreted_Acid_Thrower",
    file_stem: "gacthrot",
    name: "[LOST] Turreted Acid Thrower (gacthrot.rim)",
    manuf: "1999 Disc Vault",
    description:
      "Cut 360-degree roof-mounted Acid Thrower recovered from ui565.zfs (gacthrot.rim 4x4). Fires corrosive streams with wacidthr.wav audio and pfx_acid/pfx_boil particle bursts.",
    kind: "Weapon_Name",
    mount_point: "Roof",
    width: 4,
    height: 4,
    mask: 0xffff0000 >>> 0,
    item_type: 0,
    turreted: true,
    sprite_file: "gacthrot.rim",
    image_width: 89,
    image_height: 89,
    damage: 1450,
    ammo: 18,
    armor_points: 0,
    cost: 6895,
    weight: 1650,
    is_lost: true,
  },
  {
    id: "Turreted_IR_Missile_Launcher",
    file_stem: "grlirmit",
    name: "[LOST] Turreted AIM-nein IR Missile (grlirmit.rim)",
    manuf: "Lockwell Global (1999 Disc Vault)",
    description:
      "Cut 360-degree roof-mounted AIM-nein IR Missile Launcher recovered from ui565.zfs (grlirmit.rim 3x4), wpnicon1.bmp slot 9, and i82sim.dll 0x101bf95e (grlirmit.wdf). Tracks and launches heat-seeking missiles across a full 360-degree roof turret arc.",
    kind: "Weapon_Name",
    mount_point: "Roof",
    width: 3,
    height: 4,
    mask: 0x3ffe0000 >>> 0,
    item_type: 0,
    turreted: true,
    sprite_file: "grlirmit.rim",
    image_width: 67,
    image_height: 89,
    damage: 7500,
    ammo: 10,
    armor_points: 0,
    cost: 4295,
    weight: 2600,
    is_lost: true,
  },
  {
    id: "Turreted_Radar_Missile_Launcher",
    file_stem: "grradmit",
    name: "[LOST] Turreted Dr. Radar Missile (grradmit.rim)",
    manuf: "4U Propulsion (1999 Disc Vault)",
    description:
      "Cut 360-degree roof-mounted Dr. Radar Missile Launcher recovered from ui565.zfs (grradmit.rim 4x4), wpnicon1.bmp slot 11, and i82sim.dll 0x101bfcab (grradmit.wdf). Locks and launches devastating radar-guided missiles across a full roof turret arc.",
    kind: "Weapon_Name",
    mount_point: "Roof",
    width: 4,
    height: 4,
    mask: 0x1fff0000 >>> 0,
    item_type: 0,
    turreted: true,
    sprite_file: "grradmit.rim",
    image_width: 89,
    image_height: 89,
    damage: 10000,
    ammo: 8,
    armor_points: 0,
    cost: 8495,
    weight: 4800,
    is_lost: true,
  },
  {
    id: "PopUp_Mine_Dropper",
    file_stem: "gbilmin",
    name: "[LOST] Pop-Up Bouncing Mine (gbilmin.rim)",
    manuf: "1999 Disc Vault",
    description:
      "Cut 2x3 bouncing anti-vehicle mine dropper recovered from ui565.zfs (gbilmin.rim). Launches upward before airbursting when a vehicle or pedestrian enters its sensor radius.",
    kind: "Weapon_Name",
    mount_point: "Dropper",
    width: 2,
    height: 3,
    mask: 0xfc000000 >>> 0,
    item_type: 0,
    turreted: false,
    sprite_file: "gbilmin.rim",
    image_width: 45,
    image_height: 67,
    damage: 9000,
    ammo: 12,
    armor_points: 0,
    cost: 2495,
    weight: 850,
    is_lost: true,
  },
  {
    id: "Smoke_Sprayer",
    file_stem: "gdsmoke",
    name: "[LOST] Smoke Sprayer (gdsmoke.rim)",
    manuf: "1999 Disc Vault",
    description:
      "Cut rear smokescreen dropper recovered from ui565.zfs (gdsmoke.rim 1x4) and i82sim.dll (0x101c0621). Blanks pursuers' radar locks with dense obscuring smoke clouds.",
    kind: "Weapon_Name",
    mount_point: "Dropper",
    width: 1,
    height: 4,
    mask: 0xf0000000 >>> 0,
    item_type: 0,
    turreted: false,
    sprite_file: "gdsmoke.rim",
    image_width: 23,
    image_height: 89,
    damage: 0,
    ammo: 14,
    armor_points: 0,
    cost: 1495,
    weight: 500,
    is_lost: true,
  },
  {
    id: "Acid_Shielding",
    file_stem: "gshacid",
    name: "[LOST] Acid Shielding (gshacid.rim)",
    manuf: "1999 Disc Vault",
    description:
      "Cut corrosive-resistant chassis coating recovered from ui565.zfs (gshacid.rim 4x1). Blocks Acid Thrower corrosion and neutralizes acid damage-over-time.",
    kind: "Weapon_Name",
    mount_point: "Shield",
    width: 4,
    height: 1,
    mask: 0xf0000000 >>> 0,
    item_type: 2,
    turreted: false,
    sprite_file: "gshacid.rim",
    image_width: 89,
    image_height: 23,
    damage: 0,
    ammo: 0,
    armor_points: 0,
    cost: 1995,
    weight: 2600,
    is_lost: true,
  },
  {
    id: "Acid-X_Special_1",
    file_stem: "gspacid1",
    name: "[LOST] Acid-X Neutralizer (2x1)",
    manuf: "1999 Disc Vault",
    description:
      "Cut horizontal 2x1 Acid-X countermeasure recovered from ui565.zfs (gspacid1.rim). Instantly neutralizes active acid corrosion and clears the G_alacid warning lamp.",
    kind: "Weapon_Name",
    mount_point: "Special",
    width: 2,
    height: 1,
    mask: 0xc0000000 >>> 0,
    item_type: 1,
    turreted: false,
    sprite_file: "gspacid1.rim",
    image_width: 45,
    image_height: 23,
    damage: 0,
    ammo: 5,
    armor_points: 0,
    cost: 795,
    weight: 350,
    is_lost: true,
  },
  {
    id: "Acid-X_Special_2",
    file_stem: "gspacid2",
    name: "[LOST] Acid-X Neutralizer (1x2)",
    manuf: "1999 Disc Vault",
    description:
      "Cut vertical 1x2 Acid-X countermeasure recovered from ui565.zfs (gspacid2.rim). Instantly neutralizes active acid corrosion and clears the G_alacid warning lamp.",
    kind: "Weapon_Name",
    mount_point: "Special",
    width: 1,
    height: 2,
    mask: 0xc0000000 >>> 0,
    item_type: 1,
    turreted: false,
    sprite_file: "gspacid2.rim",
    image_width: 23,
    image_height: 45,
    damage: 0,
    ammo: 5,
    armor_points: 0,
    cost: 795,
    weight: 350,
    is_lost: true,
  },
  {
    id: "Radar-X_Special_1",
    file_stem: "gspcloa1",
    name: "[LOST] Radar-X Stealth Cloak (2x1)",
    manuf: "1999 Disc Vault",
    description:
      "Cut horizontal 2x1 Radar-X electronic stealth cloak recovered from ui565.zfs (gspcloa1.rim). Hides your vehicle from enemy radar blips and breaks IR/Radar missile locks for 8 seconds.",
    kind: "Weapon_Name",
    mount_point: "Special",
    width: 2,
    height: 1,
    mask: 0xc0000000 >>> 0,
    item_type: 1,
    turreted: false,
    sprite_file: "gspcloa1.rim",
    image_width: 45,
    image_height: 23,
    damage: 0,
    ammo: 3,
    armor_points: 0,
    cost: 1895,
    weight: 420,
    is_lost: true,
  },
  {
    id: "Radar-X_Special_2",
    file_stem: "gspcloa2",
    name: "[LOST] Radar-X Stealth Cloak (1x2)",
    manuf: "1999 Disc Vault",
    description:
      "Cut vertical 1x2 Radar-X electronic stealth cloak recovered from ui565.zfs (gspcloa2.rim). Hides your vehicle from enemy radar blips and breaks IR/Radar missile locks for 8 seconds.",
    kind: "Weapon_Name",
    mount_point: "Special",
    width: 1,
    height: 2,
    mask: 0xc0000000 >>> 0,
    item_type: 1,
    turreted: false,
    sprite_file: "gspcloa2.rim",
    image_width: 23,
    image_height: 45,
    damage: 0,
    ammo: 3,
    armor_points: 0,
    cost: 1895,
    weight: 420,
    is_lost: true,
  },
];

export class TetrisGarage {
  constructor({ catalog, uiAssetUrl, getCustomPaints, onEquipVdf, onNavigate, onStateChange }) {
    this.catalog = catalog;
    this.uiAssetUrl = uiAssetUrl;
    this.getCustomPaints = getCustomPaints;
    this.onEquipVdf = onEquipVdf;
    this.onNavigate = onNavigate;
    this.onStateChange = onStateChange;

    this.baseVehicles = catalog.vehicles || [];
    this.baseWeapons = catalog.weapons || [];
    this.lostUnlocked = false;
    this.vehicles = [...this.baseVehicles];
    this.weapons = [...this.baseWeapons];
    this.grids = { Bike: CUT_MOTORCYCLE_GRID_DEF, ...(catalog.grids || {}) };
    this.weaponByKey = new Map();
    this._rebuildWeaponIndex();

    this.savedVariants = loadSavedVariants();
    this.classFilter = "All";
    this.activeTab = "weapons";
    this.selectedPart = null;
    this.hoveredPart = null;
    this.dragPart = null;
    this.roomRules = {
      max_value: 0,
      max_weight_class: "",
      restrict_flags: [],
    };
    this.ruleWarning = "";

    this.state = {
      vehicleVdf: "litstock.vdf",
      variantName: "Preconfig A",
      paint: "",
      engine: 0,
      transmission: 0,
      suspension: 0,
      brakes: 0,
      placements: [],
    };
    this.initialSnapshot = null;

    this.loadVehicle("litstock.vdf", "Preconfig A");
  }

  currentVehicle() {
    return this.vehicles.find((v) => v.vdf === this.state.vehicleVdf) || this.vehicles[0];
  }

  _rebuildWeaponIndex() {
    this.weaponByKey = new Map();
    for (const w of this.weapons) {
      this.weaponByKey.set(w.id.toLowerCase(), w);
      this.weaponByKey.set(w.file_stem.toLowerCase(), w);
      this.weaponByKey.set(w.name.toLowerCase(), w);
    }
  }

  setLostUnlocked(enabled) {
    const next = Boolean(enabled);
    this.lostUnlocked = next;
    this.vehicles = next
      ? [...this.baseVehicles, ...LOST_VAULT_GARAGE_VEHICLES]
      : [...this.baseVehicles];
    this.weapons = next
      ? [...this.baseWeapons, ...LOST_VAULT_GARAGE_PARTS]
      : [...this.baseWeapons];
    this._rebuildWeaponIndex();
    if (!next && this.selectedPart?.is_lost) {
      this.selectedPart = null;
    }
    if (!next && this.classFilter === "Lost") {
      this.classFilter = "All";
    }
    if (typeof document !== "undefined") {
      const lostTab = document.querySelector('[data-pc-class="Lost"]');
      if (lostTab) lostTab.style.display = next ? "" : "none";
      this.renderChassisScreen();
      this.renderCustomizer();
    }
  }

  currentGridDef() {
    const car = this.currentVehicle();
    if (!car) return null;
    return this.grids[car.grid_key] || this.grids[car.class] || this.grids.Large || Object.values(this.grids)[0] || null;
  }

  setRoomRules(rules) {
    const maxVal = Math.max(0, Number(rules?.max_value) || 0);
    const maxWeight = normalizeWeightClass(rules?.max_weight_class);
    const rawFlags = Array.isArray(rules?.restrict_flags) ? rules.restrict_flags : [];
    const flags = [];
    for (const raw of rawFlags) {
      const f = String(raw || "").trim().toLowerCase();
      if (f && !flags.includes(f)) flags.push(f);
    }
    this.roomRules = {
      max_value: maxVal,
      max_weight_class: maxWeight,
      restrict_flags: flags,
    };
    this.ruleWarning = "";
    if (typeof document !== "undefined") {
      this.renderCustomizer();
      this.renderChassisScreen();
    }
  }

  hasActiveRoomRules() {
    return (
      this.roomRules.max_value > 0 ||
      Boolean(this.roomRules.max_weight_class) ||
      this.roomRules.restrict_flags.length > 0
    );
  }

  roomRulesSummaryParts() {
    const parts = [];
    if (this.roomRules.max_value > 0) {
      parts.push(`MAX $${this.roomRules.max_value.toLocaleString()}`);
    }
    if (this.roomRules.max_weight_class) {
      parts.push(`MAX ${weightClassLabel(this.roomRules.max_weight_class).toUpperCase()}`);
    }
    for (const flag of this.roomRules.restrict_flags) {
      parts.push(formatRestrictFlag(flag).toUpperCase());
    }
    return parts;
  }

  validateRoomRules() {
    const car = this.currentVehicle();
    const totals = this.computeTotals();
    const vehClass = vehicleWeightClassInfo(car);
    const violations = [];
    const badPartIds = new Set();

    const costOver = this.roomRules.max_value > 0 && totals.cost > this.roomRules.max_value;
    if (costOver) {
      violations.push(
        `Your vehicle is valued at $${totals.cost.toLocaleString()} - The limit is $${this.roomRules.max_value.toLocaleString()}.`,
      );
    }

    const maxRank = weightClassRank(this.roomRules.max_weight_class);
    const weightOver = Number.isFinite(maxRank) && vehClass.rank > maxRank;
    if (weightOver) {
      const classHint =
        maxRank === 0
          ? "Only Compact cars are allowed."
          : maxRank === 1
            ? "Only Compact and Mid-size cars are allowed."
            : maxRank === 2
              ? "Trucks/Other type vehicles are not allowed."
              : `Max ${weightClassLabel(this.roomRules.max_weight_class)} allowed.`;
      violations.push(
        `Your vehicle is over the weight class limit (${classHint})`,
      );
    }

    if (this.roomRules.restrict_flags.length > 0) {
      const seenPartReasons = new Set();
      for (const pl of this.state.placements) {
        const wp = this.weaponByKey.get(pl.partId.toLowerCase());
        if (!wp) continue;
        const bannedFlag = partViolatesRestrictFlags(wp, this.roomRules.restrict_flags);
        if (bannedFlag) {
          badPartIds.add(wp.id.toLowerCase());
          const reason = `${wp.name} (${formatRestrictFlag(bannedFlag)})`;
          if (!seenPartReasons.has(reason)) {
            seenPartReasons.add(reason);
            violations.push(`RESTRICTED: ${reason}`);
          }
        }
      }
    }

    return {
      ok: violations.length === 0,
      violations,
      badPartIds,
      costOver,
      weightOver,
      totals,
      vehClass,
    };
  }

  enforceRoomRules(actionLabel = "CONFIGURATION EXCEEDS GAME LIMITS") {
    const check = this.validateRoomRules();
    if (!check.ok) {
      this.ruleWarning = `[CONFIGURATION EXCEEDS GAME LIMITS // ${actionLabel}] ${check.violations.join(" | ")}`;
      window.__i82PlaySfx?.("btclick.wav", 0.55);
      this.renderRuleDisplays(check);
      return false;
    }
    this.ruleWarning = "";
    this.renderRuleDisplays(check);
    return true;
  }

  renderRuleDisplays(precomputedCheck = null) {
    if (typeof document === "undefined") return;
    const check = precomputedCheck || this.validateRoomRules();
    const active = this.hasActiveRoomRules();
    const summary = this.roomRulesSummaryParts().join(" · ");

    const headerRulesEl = document.getElementById("tg-header-rules");
    if (headerRulesEl) {
      if (active) {
        headerRulesEl.textContent = `ROOM CAP: ${summary}`;
        headerRulesEl.style.color = check.ok ? "#6ce890" : "#ff6b6b";
      } else {
        headerRulesEl.textContent = "DRAG OR CLICK PARTS ONTO CHASSIS GRID";
        headerRulesEl.style.color = "";
      }
    }

    for (const stripId of ["tg-rules-strip", "pc-rules-strip"]) {
      const stripEl = document.getElementById(stripId);
      if (!stripEl) continue;
      stripEl.hidden = !active;
      if (active) {
        stripEl.classList.toggle("violation", !check.ok);
        stripEl.textContent = check.ok
          ? `ACTIVE ROOM RULES: ${summary} — VEHICLE COMPLIANT`
          : `ACTIVE ROOM RULES: ${summary} — NON-COMPLIANT (${check.violations.length})`;
      }
    }

    const warningText =
      this.ruleWarning ||
      (!check.ok ? `[ROOM RULE VIOLATION] ${check.violations.join(" | ")}` : "");
    for (const warnId of ["tg-rule-warning", "pc-rule-warning"]) {
      const warnEl = document.getElementById(warnId);
      if (!warnEl) continue;
      warnEl.hidden = !warningText;
      warnEl.textContent = warningText;
    }
  }

  reservedInternalCells() {
    return this.state.engine + this.state.transmission + this.state.suspension + this.state.brakes;
  }

  lockedInternalMap() {
    const map = new Map();
    const grid = this.currentGridDef();
    if (!grid) return map;
    let remaining = this.reservedInternalCells();
    const intSpaces = grid.spaces
      .filter((s) => s.name.toLowerCase().startsWith("intspace"))
      .sort((a, b) => b.name.localeCompare(a.name));
    for (const sp of intSpaces) {
      const set = new Set();
      for (let r = sp.height - 1; r >= 0 && remaining > 0; r--) {
        for (let c = sp.width - 1; c >= 0 && remaining > 0; c--) {
          if (maskBit(sp.mask, sp.width, c, r)) {
            set.add(`${c},${r}`);
            remaining--;
          }
        }
      }
      map.set(sp.name, set);
    }
    return map;
  }

  canPlace(part, space, gx, gy, ignorePlacementIdx = -1, ignoreAllOccupied = false) {
    if (!part || !space) return false;
    if (!partAllowedInSpace(part, space)) return false;
    if (part.item_type === 2 && part.file_stem !== "garmor") {
      // M9 retail readme limit: at most 1 shield (armor excluded)
      const hasShield = this.state.placements.some((pl, idx) => {
        if (idx === ignorePlacementIdx) return false;
        const wp = this.weaponByKey.get(pl.partId.toLowerCase());
        return wp && wp.item_type === 2 && wp.file_stem !== "garmor";
      });
      if (hasShield) return false;
    }
    if (part.item_type === 1) {
      // M9 retail readme limit: at most 2 specials
      const specialCount = this.state.placements.filter((pl, idx) => {
        if (idx === ignorePlacementIdx) return false;
        const wp = this.weaponByKey.get(pl.partId.toLowerCase());
        return wp && wp.item_type === 1;
      }).length;
      if (specialCount >= 2) return false;
    }
    if (gx < 0 || gy < 0 || gx + part.width > space.width || gy + part.height > space.height) {
      return false;
    }
    const locked = this.lockedInternalMap().get(space.name) || new Set();
    const occupied = new Set();
    if (!ignoreAllOccupied) {
      this.state.placements.forEach((pl, idx) => {
        if (idx === ignorePlacementIdx || pl.spaceName !== space.name) return;
        const wp = this.weaponByKey.get(pl.partId.toLowerCase());
        if (!wp) return;
        for (let r = 0; r < wp.height; r++) {
          for (let c = 0; c < wp.width; c++) {
            if (maskBit(wp.mask, wp.width, c, r)) {
              occupied.add(`${pl.x + c},${pl.y + r}`);
            }
          }
        }
      });
    }

    for (let r = 0; r < part.height; r++) {
      for (let c = 0; c < part.width; c++) {
        if (!maskBit(part.mask, part.width, c, r)) continue;
        const tx = gx + c;
        const ty = gy + r;
        if (!maskBit(space.mask, space.width, tx, ty)) return false;
        const key = `${tx},${ty}`;
        if (locked.has(key) || occupied.has(key)) return false;
      }
    }
    return true;
  }

  resolveSnapAnchor(part, space, hoverCol, hoverRow) {
    if (!part || !space || !partAllowedInSpace(part, space)) return null;
    if (this.canPlace(part, space, hoverCol, hoverRow)) {
      return { x: hoverCol, y: hoverRow, blocked: false };
    }
    let bestFree = null;
    let bestFreeDist = Infinity;
    let bestBlocked = null;
    let bestBlockedDist = Infinity;
    for (let gy = 0; gy <= space.height - part.height; gy++) {
      for (let gx = 0; gx <= space.width - part.width; gx++) {
        const cx = gx + (part.width - 1) * 0.5;
        const cy = gy + (part.height - 1) * 0.5;
        const dist = (cx - hoverCol) ** 2 + (cy - hoverRow) ** 2;
        if (this.canPlace(part, space, gx, gy)) {
          if (dist < bestFreeDist) {
            bestFreeDist = dist;
            bestFree = { x: gx, y: gy, blocked: false };
          }
        } else if (this.canPlace(part, space, gx, gy, -1, true)) {
          if (dist < bestBlockedDist) {
            bestBlockedDist = dist;
            bestBlocked = { x: gx, y: gy, blocked: true };
          }
        }
      }
    }
    return bestFree || bestBlocked;
  }

  placePart(part, spaceName, gx, gy) {
    const bannedFlag = partViolatesRestrictFlags(part, this.roomRules.restrict_flags);
    if (bannedFlag) {
      this.ruleWarning = `[DYNADYNE 8200 // PART BANNED] ${part.name} violates room rule: ${formatRestrictFlag(bannedFlag)}.`;
      this.placementHint = `${part.name} is banned in this room (${formatRestrictFlag(bannedFlag)}).`;
      window.__i82PlaySfx?.("notfit.wav", 0.55);
      this.renderInfoBox();
      this.renderRuleDisplays();
      return false;
    }
    const grid = this.currentGridDef();
    const space = grid?.spaces.find((s) => s.name === spaceName);
    if (!space) return false;
    const snap = this.resolveSnapAnchor(part, space, gx, gy);
    if (!snap || snap.blocked) {
      if (snap?.blocked) {
        this.placementHint = `${part.name} fits in ${space.name} — click existing mounted part(s) there to clear space first.`;
        window.__i82PlaySfx?.("notfit.wav", 0.52);
        this.renderInfoBox();
      }
      return false;
    }
    this.placementHint = "";
    this.ruleWarning = "";
    this.state.placements.push({ spaceName, x: snap.x, y: snap.y, partId: part.id });
    const fitWav = ["fit0.wav", "fit1.wav", "fit2.wav"][this.state.placements.length % 3];
    window.__i82PlaySfx?.(fitWav, 0.58);
    this.renderCustomizer();
    this.onStateChange?.(this.currentVehicle(), this.state);
    return true;
  }

  removePlacement(idx) {
    if (idx < 0 || idx >= this.state.placements.length) return;
    this.state.placements.splice(idx, 1);
    this.placementHint = "";
    this.ruleWarning = "";
    window.__i82PlaySfx?.("listclick.wav", 0.50);
    this.renderCustomizer();
    this.onStateChange?.(this.currentVehicle(), this.state);
  }

  loadVehicle(vdfFile, preferVariantName = null) {
    const car = this.vehicles.find((v) => v.vdf === vdfFile) || this.vehicles[0];
    if (!car) return;
    this.state.vehicleVdf = car.vdf;
    const grid = this.currentGridDef();
    const spaces = grid?.spaces || [];

    let variant = null;
    if (preferVariantName) {
      variant =
        car.variants?.find((v) => v.variant_name.toLowerCase() === preferVariantName.toLowerCase()) ||
        this.savedVariants.find((v) => v.vehicleVdf === car.vdf && v.variantName === preferVariantName);
    }
    if (!variant) {
      variant =
        car.variants?.find((v) => v.variant_name.toLowerCase().startsWith("preconfig")) ||
        car.variants?.[0] ||
        null;
    }

    if (variant && variant.placements) {
      this.state = JSON.parse(JSON.stringify(variant));
    } else if (variant) {
      this.state.variantName = variant.variant_name || "Custom";
      this.state.paint = variant.paint || car.paints?.[0] || "";
      this.state.engine = variant.engine || 0;
      this.state.transmission = variant.transmission || 0;
      this.state.suspension = variant.suspension || 0;
      this.state.brakes = variant.brakes || 0;
      this.state.placements = [];

      const loadItems = (items) => {
        for (const it of items || []) {
          const part = this.weaponByKey.get((it.name || "").toLowerCase());
          if (!part) continue;
          const spName = vdfMountToSpaceName(it.mount, spaces);
          const sp = spaces.find((s) => s.name === spName);
          if (sp && this.canPlace(part, sp, it.x ?? 0, it.y ?? 0)) {
            this.state.placements.push({ spaceName: sp.name, x: it.x ?? 0, y: it.y ?? 0, partId: part.id });
          } else {
            this.tryAutoPlace(part, sp ? [sp] : spaces);
          }
        }
      };
      loadItems(variant.weapons);
      loadItems(variant.specials);
      loadItems(variant.shields);
    } else {
      this.state.variantName = "Stock";
      this.state.paint = car.paints?.[0] || "";
      this.state.engine = 0;
      this.state.transmission = 0;
      this.state.suspension = 0;
      this.state.brakes = 0;
      this.state.placements = [];
    }

    this.ruleWarning = "";
    this.initialSnapshot = JSON.stringify(this.state);
    this.renderAll();
    this.onStateChange?.(car, this.state);
  }

  tryAutoPlace(part, candidateSpaces) {
    for (const sp of candidateSpaces) {
      for (let y = 0; y < sp.height; y++) {
        for (let x = 0; x < sp.width; x++) {
          if (this.canPlace(part, sp, x, y)) {
            this.state.placements.push({ spaceName: sp.name, x, y, partId: part.id });
            return true;
          }
        }
      }
    }
    return false;
  }

  setUpgradeTier(field, val) {
    const prev = this.state[field];
    this.state[field] = val;
    if (this.reservedInternalCells() > 10) {
      this.state[field] = prev;
      return;
    }
    const lockedNow = this.lockedInternalMap();
    this.state.placements = this.state.placements.filter((pl) => {
      const locked = lockedNow.get(pl.spaceName);
      if (!locked || !locked.size) return true;
      const wp = this.weaponByKey.get(pl.partId.toLowerCase());
      if (!wp) return true;
      for (let r = 0; r < wp.height; r++) {
        for (let c = 0; c < wp.width; c++) {
          if (maskBit(wp.mask, wp.width, c, r) && locked.has(`${pl.x + c},${pl.y + r}`)) {
            return false;
          }
        }
      }
      return true;
    });
    this.ruleWarning = "";
    this.entryCost = this.computeTotals().cost;
    this.renderCustomizer();
    this.onStateChange?.(this.currentVehicle(), this.state);
  }

  computeTotals() {
    const car = this.currentVehicle();
    if (!car) return { cost: 0, weight: 0, armor: 0, hp: 0, intUsed: 0 };
    // Retail I82ShellDll 0x100293a0: truncate base chassis cost, then add each mounted WDF
    // price and four component tier costs, truncating after each step.
    let cost = Math.trunc(car.cost || 0);
    cost = Math.trunc(cost + (this.catalog.engine_tiers?.[this.state.engine]?.cost || 0));
    cost = Math.trunc(cost + (this.catalog.transmission_tiers?.[this.state.transmission]?.cost || 0));
    cost = Math.trunc(cost + (this.catalog.suspension_tiers?.[this.state.suspension]?.cost || 0));
    cost = Math.trunc(cost + (this.catalog.brakes_tiers?.[this.state.brakes]?.cost || 0));
    let weight = Math.round(car.weight_lb || 3200);
    // Retail I82ShellDll 0x10029340: armor total = CDF.armor + sum(mounted WDF.armor_points).
    let armor = Math.trunc(car.armor || 10000);

    for (const pl of this.state.placements) {
      const wp = this.weaponByKey.get(pl.partId.toLowerCase());
      if (!wp) continue;
      cost = Math.trunc(cost + (wp.cost || 0));
      weight += wp.weight || 0;
      armor += Math.trunc(wp.armor_points || 0);
    }

    const hpTiers = car.engine_power_tiers || [car.engine_power || 260];
    const hp = Math.round(hpTiers[Math.min(this.state.engine, hpTiers.length - 1)] || car.engine_power || 260);

    let intUsed = this.reservedInternalCells();
    for (const pl of this.state.placements) {
      if (!pl.spaceName.toLowerCase().startsWith("intspace")) continue;
      const wp = this.weaponByKey.get(pl.partId.toLowerCase());
      if (!wp) continue;
      for (let r = 0; r < wp.height; r++) {
        for (let c = 0; c < wp.width; c++) {
          if (maskBit(wp.mask, wp.width, c, r)) intUsed++;
        }
      }
    }
    return { cost, weight, armor, hp, intUsed };
  }

  buildVdfText() {
    const car = this.currentVehicle();
    if (!car) return "";
    const totals = this.computeTotals();
    const vname = (this.state.variantName || "Custom").trim().replace(/[\r\n]/g, "") || "Custom";
    const carIdx = Math.max(
      0,
      this.vehicles.findIndex((v) => v.vdf === car.vdf),
    );
    const stockIdx = Math.max(
      0,
      (car.variants || []).findIndex(
        (v) => v.variant_name.toLowerCase() === vname.toLowerCase(),
      ),
    );
    const lines = [
      "Vehicle_Object",
      "Vehicle_Data {",
      `\tVariant_Name = ${vname}`,
      `\tCost = ${totals.cost}.00`,
      `\tChassis = ${car.chassis}`,
      `\tWeight = ${totals.weight}`,
      `\tTopSpeed = 0`,
      `\tZeroToSixty = 0.00`,
      `\tTurn = 0`,
      `\tLateral = 0.00`,
      `\tStop = 0`,
      `\tArmor = ${totals.armor}`,
      `\tEngine = ${this.state.engine}`,
      `\tTransmission = ${this.state.transmission}`,
      `\tSuspension = ${this.state.suspension}`,
      `\tBrakes = ${this.state.brakes}`,
      `\tIndex = ${carIdx}`,
      `\tStock_Index = ${stockIdx}`,
    ];
    if (this.state.paint) lines.push(`\tPaint = ${this.state.paint}`);

    const wBlocks = [];
    const spBlocks = [];
    const shBlocks = [];
    for (const pl of this.state.placements) {
      const wp = this.weaponByKey.get(pl.partId.toLowerCase());
      if (!wp) continue;
      const mount = canonicalSpaceToVdfMount(pl.spaceName, wp);
      const blk = `\t\t${mount} {\r\n\t\t\tName = ${wp.id}\r\n\t\t\tX = ${pl.x}\r\n\t\t\tY = ${pl.y}\r\n\t\t}`;
      if (wp.item_type === 1) spBlocks.push(blk);
      else if (wp.item_type === 2) shBlocks.push(blk);
      else wBlocks.push(blk);
    }

    lines.push("\tWeapons {");
    lines.push(...wBlocks);
    lines.push("\t}");
    lines.push("\tSpecials {");
    lines.push(...spBlocks);
    lines.push("\t}");
    lines.push("\tShields {");
    lines.push(...shBlocks);
    lines.push("\t}");
    lines.push("}");
    return lines.join("\r\n");
  }

  saveCurrentVariant() {
    if (!this.enforceRoomRules("SAVE BLOCKED")) return false;
    const copy = JSON.parse(JSON.stringify(this.state));
    const idx = this.savedVariants.findIndex(
      (v) => v.vehicleVdf === copy.vehicleVdf && v.variantName.toLowerCase() === copy.variantName.toLowerCase(),
    );
    if (idx >= 0) this.savedVariants[idx] = copy;
    else this.savedVariants.push(copy);
    saveSavedVariants(this.savedVariants);
    this.renderChassisScreen();
    return true;
  }

  deleteSavedVariant(vehicleVdf, variantName) {
    this.savedVariants = this.savedVariants.filter(
      (v) => !(v.vehicleVdf === vehicleVdf && v.variantName === variantName),
    );
    saveSavedVariants(this.savedVariants);
    this.renderChassisScreen();
  }

  renderAll() {
    this.renderCustomizer();
    this.renderChassisScreen();
    this.renderRepaintScreen();
  }

  renderCustomizer() {
    const car = this.currentVehicle();
    const grid = this.currentGridDef();
    if (!car || !grid) return;

    const partsEl = document.getElementById("tg-parts-body");
    const boardEl = document.getElementById("tg-board");
    const snapEl = document.getElementById("tg-snap");
    const titleEl = document.getElementById("tg-title");
    const variantInput = document.getElementById("tg-variant-name");

    if (titleEl) titleEl.textContent = `VEHICLE CUSTOMIZATION — ${car.name} (${car.class})`;
    if (snapEl) snapEl.src = this.uiAssetUrl(car.snap_file);
    if (variantInput && document.activeElement !== variantInput) {
      variantInput.value = this.state.variantName;
    }

    document.querySelectorAll("[data-tg-tab]").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.tgTab === this.activeTab);
    });

    if (partsEl) {
      if (this.activeTab === "internal") {
        const makeSlider = (label, field, tiers) => {
          const cur = this.state[field];
          const max = tiers.length - 1;
          const tierRows = tiers
            .map((_, i) => {
              const revIdx = max - i;
              const tier = tiers[revIdx];
              const active = cur === revIdx ? " active" : "";
              return `<button type="button" class="tg-tier-btn${active}" data-up-field="${field}" data-up-val="${revIdx}">
                <span>${tier.name}</span><small>${tier.cost ? `$${tier.cost}` : "Stock"}</small>
              </button>`;
            })
            .join("");
          return `<div class="tg-up-group">
            <div class="tg-up-head"><strong>${label}</strong><small>Tier ${cur}/${max} (${cur} slot${cur === 1 ? "" : "s"})</small></div>
            <div class="tg-up-tiers">${tierRows}</div>
          </div>`;
        };
        partsEl.innerHTML =
          `<div class="tg-up-note">Each upgrade above Stock consumes 1 cell from Internal Bay (10 max).</div>` +
          makeSlider("Engine", "engine", this.catalog.engine_tiers || []) +
          makeSlider("Transmission", "transmission", this.catalog.transmission_tiers || []) +
          makeSlider("Suspension", "suspension", this.catalog.suspension_tiers || []) +
          makeSlider("Brakes", "brakes", this.catalog.brakes_tiers || []);

        partsEl.querySelectorAll("[data-up-field]").forEach((btn) => {
          btn.addEventListener("click", () => {
            this.setUpgradeTier(btn.dataset.upField, Number(btn.dataset.upVal));
          });
        });
      } else {
        const wantType = this.activeTab === "weapons" ? 0 : this.activeTab === "specials" ? 1 : 2;
        const list = this.weapons.filter((w) => w.item_type === wantType);
        partsEl.replaceChildren(
          ...list.map((part) => {
            const bannedFlag = partViolatesRestrictFlags(part, this.roomRules.restrict_flags);
            const item = document.createElement("div");
            item.className = `tg-part-item${this.selectedPart?.id === part.id ? " selected" : ""}${bannedFlag ? " restricted" : ""}`;
            item.draggable = !bannedFlag;
            const badge = part.turreted
              ? `TUR ${part.width}×${part.height}`
              : part.mount_point === "Bumper"
                ? `BMP ${part.width}×${part.height}`
                : part.mount_point === "Dropper"
                  ? `DRP ${part.width}×${part.height}`
                  : `${part.width}×${part.height}`;
            const banTag = bannedFlag ? `<span class="tg-part-ban">BANNED</span>` : "";
            item.innerHTML = `
              <img class="tg-part-thumb" src="${this.uiAssetUrl(part.sprite_file)}" alt="${part.name}">
              <div class="tg-part-meta">
                <div class="tg-part-name">${part.name}</div>
                <div class="tg-part-sub">$${part.cost} &middot; ${part.weight} lb &middot; <span>${badge}</span>${banTag}</div>
              </div>
            `;
            item.addEventListener("mouseenter", () => {
              this.hoveredPart = part;
              this.renderInfoBox();
            });
            item.addEventListener("click", () => {
              this.selectedPart = this.selectedPart?.id === part.id ? null : part;
              this.hoveredPart = part;
              this.renderCustomizer();
            });
            item.addEventListener("dblclick", () => {
              if (bannedFlag) {
                this.ruleWarning = `[DYNADYNE 8200 // PART BANNED] ${part.name} violates room rule: ${formatRestrictFlag(bannedFlag)}.`;
                window.__i82PlaySfx?.("btclick.wav", 0.5);
                this.renderRuleDisplays();
                return;
              }
              this.tryAutoPlace(part, grid.spaces);
              this.renderCustomizer();
            });
            item.addEventListener("dragstart", (e) => {
              if (bannedFlag) {
                e.preventDefault();
                return;
              }
              this.dragPart = part;
              this.selectedPart = part;
              e.dataTransfer?.setData("text/plain", part.id);
            });
            item.addEventListener("dragend", () => {
              this.dragPart = null;
            });
            return item;
          }),
        );
      }
    }

    const ruleCheck = this.validateRoomRules();

    if (boardEl) {
      boardEl.style.backgroundImage = `url("${this.uiAssetUrl(car.silhouette_file)}")`;
      boardEl.replaceChildren();

      const lockedMap = this.lockedInternalMap();
      const ox = 366;
      const oy = 68;
      const scaleX = 214 / 183;
      const scaleY = 426 / 409;

      const labelMap = {
        FrontSpace: "BUMPER / HOOD",
        IntSpace1: "INTERNAL BAY",
        RoofSpace: grid.spaces.find((s) => s.name === "RoofSpace")?.turreted ? "ROOF / TURRET" : "ROOF",
        RearSpace1: "REAR / DROPPER",
      };

      for (const sp of grid.spaces) {
        const spBox = document.createElement("div");
        spBox.className = "tg-space";
        const left = Math.round((sp.x - ox) * scaleX);
        const top = Math.round((sp.y - oy) * scaleY);
        spBox.style.left = `${left}px`;
        spBox.style.top = `${top}px`;
        spBox.style.width = `${sp.width * CELL_PX}px`;
        spBox.style.height = `${sp.height * CELL_PX}px`;

        if (labelMap[sp.name]) {
          const lbl = document.createElement("div");
          lbl.className = "tg-space-label";
          lbl.textContent = labelMap[sp.name];
          spBox.appendChild(lbl);
        }

        const locked = lockedMap.get(sp.name) || new Set();
        const plateRim = resolveGridPlateRim(car, sp, locked.size);
        if (plateRim) {
          spBox.classList.add("has-rim-plate");
          spBox.style.backgroundImage = `url("${this.uiAssetUrl(plateRim)}")`;
        }
        const cellEls = [];

        for (let r = 0; r < sp.height; r++) {
          for (let c = 0; c < sp.width; c++) {
            const cell = document.createElement("div");
            cell.className = "tg-cell";
            cell.style.left = `${c * CELL_PX}px`;
            cell.style.top = `${r * CELL_PX}px`;
            cell.style.width = `${CELL_PX}px`;
            cell.style.height = `${CELL_PX}px`;

            const valid = maskBit(sp.mask, sp.width, c, r);
            if (!valid) {
              cell.classList.add("tg-cell-void");
            } else if (locked.has(`${c},${r}`)) {
              cell.classList.add("tg-cell-locked");
              cell.textContent = "UPG";
              cell.title = "Reserved by Internal Component upgrade";
            } else {
              cell.classList.add("tg-cell-open");
              if (sp.name === "RoofSpace" && sp.turreted && r === 0) {
                cell.classList.add("tg-cell-turret-key");
                cell.title = "Turret mount key cell";
              }
            }

            const highlightPreview = (part) => {
              cellEls.forEach((el) => el.classList.remove("tg-ok", "tg-bad", "tg-blocked"));
              if (!part) return;
              const snap = this.resolveSnapAnchor(part, sp, c, r);
              const ax = snap ? snap.x : c;
              const ay = snap ? snap.y : r;
              const cls = snap ? (snap.blocked ? "tg-blocked" : "tg-ok") : "tg-bad";
              for (let pr = 0; pr < part.height; pr++) {
                for (let pc = 0; pc < part.width; pc++) {
                  if (!maskBit(part.mask, part.width, pc, pr)) continue;
                  const tc = ax + pc;
                  const tr = ay + pr;
                  if (tc >= 0 && tc < sp.width && tr >= 0 && tr < sp.height) {
                    cellEls[tr * sp.width + tc]?.classList.add(cls);
                  }
                }
              }
            };

            cell.addEventListener("mouseenter", () => highlightPreview(this.selectedPart));
            cell.addEventListener("mouseleave", () => cellEls.forEach((el) => el.classList.remove("tg-ok", "tg-bad", "tg-blocked")));
            cell.addEventListener("click", () => {
              if (this.selectedPart) this.placePart(this.selectedPart, sp.name, c, r);
            });
            cell.addEventListener("dragover", (e) => {
              const part = this.dragPart || this.selectedPart;
              if (!part) return;
              e.preventDefault();
              highlightPreview(part);
            });
            cell.addEventListener("dragleave", () => cellEls.forEach((el) => el.classList.remove("tg-ok", "tg-bad", "tg-blocked")));
            cell.addEventListener("drop", (e) => {
              e.preventDefault();
              cellEls.forEach((el) => el.classList.remove("tg-ok", "tg-bad", "tg-blocked"));
              const part = this.dragPart || this.selectedPart;
              if (part) this.placePart(part, sp.name, c, r);
            });

            spBox.appendChild(cell);
            cellEls.push(cell);
          }
        }

        this.state.placements.forEach((pl, idx) => {
          if (pl.spaceName !== sp.name) return;
          const part = this.weaponByKey.get(pl.partId.toLowerCase());
          if (!part) return;
          const isViolation = ruleCheck.badPartIds.has(part.id.toLowerCase());
          const piece = document.createElement("div");
          piece.className = `tg-placed${isViolation ? " tg-placed-violation" : ""}`;
          piece.style.left = `${pl.x * CELL_PX}px`;
          piece.style.top = `${pl.y * CELL_PX}px`;
          piece.style.width = `${part.width * CELL_PX}px`;
          piece.style.height = `${part.height * CELL_PX}px`;
          piece.title = isViolation
            ? `${part.name} — RESTRICTED BY ROOM RULE (click to remove)`
            : `${part.name} (click to remove)`;
          const img = document.createElement("img");
          img.src = this.uiAssetUrl(part.sprite_file);
          img.alt = part.name;
          piece.appendChild(img);
          piece.addEventListener("mouseenter", () => {
            this.hoveredPart = part;
            this.renderInfoBox();
          });
          piece.addEventListener("click", (e) => {
            e.stopPropagation();
            this.removePlacement(idx);
          });
          spBox.appendChild(piece);
        });

        boardEl.appendChild(spBox);
      }
    }

    this.renderInfoBox();
    this.renderCashBox(ruleCheck);
    this.renderRuleDisplays(ruleCheck);
  }

  renderInfoBox() {
    const infoEl = document.getElementById("tg-info-box");
    const car = this.currentVehicle();
    if (!infoEl || !car) return;
    const part = this.hoveredPart || this.selectedPart;
    if (part) {
      infoEl.innerHTML = `
        <div class="tg-info-title">${part.name}</div>
        <div class="tg-info-kv">
          <span>Price: <b>$${part.cost}</b></span>
          <span>Weight: <b>${part.weight} lb</b></span>
          <span>Size: <b>${part.width}×${part.height}</b></span>
          <span>${part.armor_points ? `Armor: <b>+${part.armor_points}</b>` : `Ammo: <b>${part.ammo || "—"}</b>`}</span>
        </div>
        <div class="tg-info-desc">${part.description || part.manuf || ""}</div>
        ${this.placementHint ? `<div style="margin-top:5px;color:#ffd066;font:600 10.5px var(--mono);">${this.placementHint}</div>` : ""}
      `;
    } else {
      const t = this.computeTotals();
      // Retail I82ShellDll 0x100135eb / 0x10014553 (U4): signed integer division by 100 ("175 pts.").
      const armorPts = Math.trunc(t.armor / 100);
      const retailDesc = (car.description || "").trim();
      infoEl.innerHTML = `
        <div class="tg-info-title">Current Vehicle</div>
        <div class="tg-info-kv">
          <span>Chassis: <b>${car.name}</b></span>
          <span>Class: <b>${car.class}</b></span>
          <span>Weight: <b>${t.weight.toLocaleString()} lbs.</b></span>
          <span>Armor: <b>${armorPts} pts.</b></span>
          <span>Power: <b>${t.hp} HP</b></span>
        </div>
        <div class="tg-info-desc">${retailDesc || "Drag or click any Weapon, Special, or Shield on the left onto matching green chassis grid cells. Click a mounted item to remove it."}</div>
      `;
    }
  }

  renderCashBox(precomputedCheck = null) {
    const cashEl = document.getElementById("tg-cash-box");
    if (!cashEl) return;
    const check = precomputedCheck || this.validateRoomRules();
    const t = check.totals;
    const budget = this.roomRules.max_value > 0 ? this.roomRules.max_value : 0;
    const costLabel =
      budget > 0
        ? `$${t.cost.toLocaleString()} / $${budget.toLocaleString()}`
        : `$${t.cost.toLocaleString()}`;
    const costColor =
      budget > 0 ? (check.costOver ? "#ff6b6b" : "#6ce890") : "";
    const remaining = budget > 0 ? budget - t.cost : null;
    const weightLabel = this.roomRules.max_weight_class
      ? `${t.weight.toLocaleString()} lbs. (${check.vehClass.label} / Max ${weightClassLabel(this.roomRules.max_weight_class)})`
      : `${t.weight.toLocaleString()} lbs.`;
    const weightColor = this.roomRules.max_weight_class
      ? check.weightOver
        ? "#ff6b6b"
        : "#6ce890"
      : "";
    const restrictRow =
      this.roomRules.restrict_flags.length > 0
        ? `<div><span>ROOM LIMITS:</span> <strong style="color:${check.badPartIds.size ? "#ff6b6b" : "#6ce890"}">${this.roomRules.restrict_flags.map(formatRestrictFlag).join(", ")}</strong></div>`
        : "";
    const formatSignedCash = (v) => (v < 0 ? `$-${Math.abs(v).toLocaleString()}` : `$${v.toLocaleString()}`);
    const entryCost = typeof this.entryCost === "number" ? this.entryCost : t.cost;
    const costDelta = t.cost - entryCost;
    const cashRows =
      budget > 0
        ? `
      <div><span>PREVIOUS BALANCE:</span> <strong>${formatSignedCash(budget)}</strong></div>
      <div><span>COST OF CHANGES:</span> <strong style="color:${costColor}">${formatSignedCash(costDelta)}</strong></div>
      <div><span>NEW BALANCE:</span> <strong style="color:${remaining < 0 ? "#ff6b6b" : "#6ce890"}">${formatSignedCash(remaining)}</strong></div>`
        : `
      <div><span>VEHICLE VALUE:</span> <strong>${costLabel}</strong></div>
      <div><span>COST OF CHANGES:</span> <strong style="color:${costDelta < 0 ? "#6ce890" : ""}">${formatSignedCash(costDelta)}</strong></div>
      <div><span>TOTAL WEIGHT:</span> <strong${weightColor ? ` style="color:${weightColor}"` : ""}>${weightLabel}</strong></div>`;
    cashEl.innerHTML = `
      ${cashRows}
      <div><span>INTERNAL BAY:</span> <strong style="color:${t.intUsed > 10 ? "#ff6b6b" : "#6ce890"}">${t.intUsed} / 10</strong></div>
      <div><span>PAINT:</span> <strong>${this.state.paint || "Stock"}</strong></div>
      ${restrictRow}
    `;
  }

  renderChassisScreen() {
    const listEl = document.getElementById("pc-car-list");
    const varEl = document.getElementById("pc-variant-list");
    const snapEl = document.getElementById("pc-snap");
    const infoEl = document.getElementById("pc-info");
    if (!listEl) return;

    document.querySelectorAll("[data-pc-class]").forEach((btn) => {
      btn.classList.toggle("active", btn.dataset.pcClass === this.classFilter);
    });

    const filtered =
      this.classFilter === "All"
        ? this.vehicles
        : this.vehicles.filter((v) => v.class.toLowerCase() === this.classFilter.toLowerCase());

    const cur = this.currentVehicle();
    listEl.replaceChildren(
      ...filtered.map((car) => {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = `dd-car-item${car.vdf === cur?.vdf ? " selected" : ""}`;
        btn.innerHTML = `<span>${car.name}</span><small>${Math.round(car.engine_power)}HP &middot; ${car.class}</small>`;
        btn.addEventListener("click", () => {
          this.loadVehicle(car.vdf);
        });
        return btn;
      }),
    );

    if (cur && snapEl) snapEl.src = this.uiAssetUrl(cur.snap_file);
    if (cur && infoEl) {
      const g = this.grids[cur.class];
      const roof = g?.spaces.find((s) => s.name === "RoofSpace");
      infoEl.innerHTML = `
        <div class="tg-info-title">${cur.name}</div>
        <div class="tg-info-kv">
          <span>Class: <b>${cur.class}</b></span>
          <span>Power: <b>${Math.round(cur.engine_power)} HP</b></span>
          <span>Weight: <b>${Math.round(cur.weight_lb)} lb</b></span>
          <span>Armor: <b>${Math.trunc((cur.armor || 0) / 100)} pts.</b></span>
          <span>Internal: <b>${cur.internal}</b></span>
          <span>Turret: <b>${roof?.turreted ? `${roof.width}×${roof.height}` : "No"}</b></span>
        </div>
      `;
    }

    if (cur && varEl) {
      const shipped = cur.variants || [];
      const custom = this.savedVariants.filter((v) => v.vehicleVdf === cur.vdf);
      const rows = [];
      for (const v of shipped) {
        const b = document.createElement("button");
        b.type = "button";
        b.className = `dd-car-item${this.state.variantName === v.variant_name ? " selected" : ""}`;
        b.innerHTML = `<span>${v.variant_name}</span><small>${v.weapons.length} wpn &middot; ${v.cost ? `$${v.cost}` : "Stock"}</small>`;
        b.addEventListener("click", () => {
          this.loadVehicle(cur.vdf, v.variant_name);
        });
        rows.push(b);
      }
      for (const v of custom) {
        const row = document.createElement("div");
        row.className = "pc-custom-row";
        const b = document.createElement("button");
        b.type = "button";
        b.className = `dd-car-item${this.state.variantName === v.variantName ? " selected" : ""}`;
        b.style.flex = "1";
        b.innerHTML = `<span>★ ${v.variantName}</span><small>${v.placements.length} parts</small>`;
        b.addEventListener("click", () => this.loadVehicle(cur.vdf, v.variantName));
        const del = document.createElement("button");
        del.type = "button";
        del.textContent = "×";
        del.title = "Delete saved variant";
        del.addEventListener("click", () => this.deleteSavedVariant(v.vehicleVdf, v.variantName));
        row.append(b, del);
        rows.push(row);
      }
      varEl.replaceChildren(...rows);
    }
    this.renderRuleDisplays();
  }

  renderRepaintScreen() {
    const car = this.currentVehicle();
    const listEl = document.getElementById("rp-paint-list");
    const prevEl = document.getElementById("rp-preview");
    const capEl = document.getElementById("rp-caption");
    if (!car || !listEl) return;

    const stockPaints = car.paints || [];
    const retailCustom = car.custom_paints || [];
    const userCustom = (this.getCustomPaints?.(car) || []).filter((n) => n.endsWith(".tga"));
    const entries = [];
    const seen = new Set();
    const pushPaint = (file, label) => {
      const key = String(file || "").trim().toLowerCase();
      if (!key || seen.has(key)) return;
      seen.add(key);
      entries.push({ file: key, label });
    };
    stockPaints.forEach((p, idx) => pushPaint(p, idx === 0 ? "Stock" : `Paint ${idx + 1}`));
    retailCustom.forEach((p, idx) => pushPaint(p, `Custom ${idx + 1}`));
    userCustom.forEach((p) => pushPaint(p, "User TGA"));

    listEl.replaceChildren(
      ...entries.map(({ file: p, label }) => {
        const btn = document.createElement("button");
        btn.type = "button";
        btn.className = `dd-pushbtn${this.state.paint === p ? " active" : ""}`;
        btn.innerHTML = `<span>${label}</span><small>${p}</small>`;
        btn.addEventListener("click", () => {
          this.state.paint = p;
          this.renderRepaintScreen();
          this.renderCashBox();
          this.onStateChange?.(car, this.state);
        });
        return btn;
      }),
    );

    const activePaint = this.state.paint || entries[0]?.file || "";
    if (prevEl && activePaint) {
      const localUrl = window.__i82LocalTgaPreview?.(activePaint);
      prevEl.src = localUrl || `${this.uiAssetUrl(activePaint)}?opaque=true`;
    }
    if (capEl) capEl.textContent = activePaint ? `${car.name} — ${activePaint}` : car.name;
  }

  wireEvents() {
    document.querySelectorAll("[data-tg-tab]").forEach((btn) => {
      btn.addEventListener("click", () => {
        this.activeTab = btn.dataset.tgTab;
        this.selectedPart = null;
        this.renderCustomizer();
      });
    });
    document.querySelectorAll("[data-pc-class]").forEach((btn) => {
      btn.addEventListener("click", () => {
        this.classFilter = btn.dataset.pcClass;
        this.renderChassisScreen();
      });
    });
    document.getElementById("tg-variant-name")?.addEventListener("input", (e) => {
      this.state.variantName = e.target.value;
    });
    document.getElementById("tg-btn-save")?.addEventListener("click", () => {
      this.saveCurrentVariant();
    });
    document.getElementById("tg-btn-undo")?.addEventListener("click", () => {
      if (this.initialSnapshot) {
        this.state = JSON.parse(this.initialSnapshot);
        this.ruleWarning = "";
        this.renderCustomizer();
        this.onStateChange?.(this.currentVehicle(), this.state);
      }
    });
    document.getElementById("tg-btn-clear")?.addEventListener("click", () => {
      this.state.placements = [];
      this.state.engine = 0;
      this.state.transmission = 0;
      this.state.suspension = 0;
      this.state.brakes = 0;
      this.ruleWarning = "";
      this.renderCustomizer();
      this.onStateChange?.(this.currentVehicle(), this.state);
    });
    document.getElementById("tg-btn-export")?.addEventListener("click", () => {
      const txt = this.buildVdfText();
      if (!txt) return;
      const slug = (this.state.variantName || "custom").toLowerCase().replace(/[^a-z0-9]+/g, "_");
      const blob = new Blob([txt], { type: "text/plain" });
      const a = document.createElement("a");
      a.href = URL.createObjectURL(blob);
      a.download = `${slug}.vdf`;
      a.click();
      URL.revokeObjectURL(a.href);
    });
    document.getElementById("tg-key-accept")?.addEventListener("click", () => {
      if (!this.enforceRoomRules("LAUNCH BLOCKED")) return;
      if (!this.saveCurrentVariant()) return;
      this.onEquipVdf?.(this.state.vehicleVdf, this.buildVdfText(), true);
    });
    document.getElementById("pc-key-customize")?.addEventListener("click", () => {
      this.onNavigate?.("garage");
    });
    document.getElementById("pc-key-drive")?.addEventListener("click", () => {
      if (!this.enforceRoomRules("LAUNCH BLOCKED")) return;
      this.onEquipVdf?.(this.state.vehicleVdf, this.buildVdfText(), true);
    });
    document.getElementById("rp-key-accept")?.addEventListener("click", () => {
      this.onNavigate?.("garage");
    });
  }
}
