/** Curated English female Resemble voices used as the Settings picker's
 *  immediate fallback; the Rust `live_voice_catalog` command is the source of
 *  truth once the shell answers. */
export type LiveVoice = {
  uuid: string;
  name: string;
  language: string;
  voice_type: string;
};

export const FALLBACK_LIVE_VOICES: LiveVoice[] = [
  { uuid: "79e2f1dc", name: "Brandy Sky", language: "en-US", voice_type: "professional" },
  { uuid: "91b49260", name: "Abigail", language: "en-US", voice_type: "rapid" },
  { uuid: "ecbe5d97", name: "Amelia", language: "en-US", voice_type: "professional" },
  { uuid: "c99f388c", name: "Anaya", language: "en-US", voice_type: "rapid" },
  { uuid: "b27f3cc0", name: "Annika", language: "en-US", voice_type: "professional" },
  { uuid: "a72d9fca", name: "Aurora", language: "en-US", voice_type: "professional" },
  { uuid: "fa66d263", name: "Beth", language: "en-US", voice_type: "professional" },
  { uuid: "e6ec3ca4", name: "Brenley", language: "en-US", voice_type: "professional" },
  { uuid: "e57e23ff", name: "Britney", language: "en-US", voice_type: "professional" },
  { uuid: "96b91cf9", name: "Charlotte", language: "en-US", voice_type: "professional" },
  { uuid: "c1faa6af", name: "Chloe", language: "en-US", voice_type: "rapid" },
  { uuid: "0b15fe25", name: "Christina", language: "en-US", voice_type: "rapid" },
  { uuid: "e8d6d3c8", name: "Darlene", language: "en-US", voice_type: "rapid" },
  { uuid: "0842fdf9", name: "Deanna", language: "en-US", voice_type: "professional" },
  { uuid: "8d93c97d", name: "Deborah", language: "en-US", voice_type: "rapid" },
  { uuid: "082cb68f", name: "Dorothy", language: "en-US", voice_type: "rapid" },
  { uuid: "637c2521", name: "Elaine", language: "en-US", voice_type: "rapid" },
  { uuid: "61fcb769", name: "Evelyn", language: "en-US", voice_type: "rapid" },
  { uuid: "cfb9967c", name: "Fiona", language: "en-US", voice_type: "rapid" },
  { uuid: "7213a9ea", name: "Grace", language: "en-US", voice_type: "rapid" },
  { uuid: "ac948df2", name: "Helena", language: "en-US", voice_type: "professional" },
  { uuid: "b119524c", name: "Julie Hoverson", language: "en-US", voice_type: "professional" },
  { uuid: "28b4cc5a", name: "Kate", language: "en-US", voice_type: "professional" },
  { uuid: "c9ee13b4", name: "Katya", language: "en-US", voice_type: "professional" },
  { uuid: "2211cb8c", name: "Kessi", language: "en-US", voice_type: "professional" },
  { uuid: "c49e1b04", name: "Laura", language: "en-US", voice_type: "rapid" },
  { uuid: "4e972f71", name: "Lauren", language: "en-US", voice_type: "rapid" },
  { uuid: "55f5b8dc", name: "Linda", language: "en-US", voice_type: "rapid" },
  { uuid: "8d516bf5", name: "Lisa", language: "en-US", voice_type: "rapid" },
  { uuid: "4884d94a", name: "Liz", language: "en-US", voice_type: "professional" },
  { uuid: "fb2d2858", name: "Lucy", language: "en-US", voice_type: "rapid" },
  { uuid: "819fcc57", name: "Luma", language: "en-US", voice_type: "rapid" },
  { uuid: "ae8223ca", name: "Luna", language: "en-US", voice_type: "professional" },
  { uuid: "1cf47426", name: "Marisol", language: "en-US", voice_type: "rapid" },
  { uuid: "7d94218f", name: "Maureen", language: "en-US", voice_type: "professional" },
  { uuid: "08975946", name: "Meera", language: "en-US", voice_type: "rapid" },
  { uuid: "1c49e774", name: "Melody", language: "en-US", voice_type: "professional" },
  { uuid: "db37643c", name: "Niki", language: "en-US", voice_type: "professional" },
  { uuid: "a9fc5a41", name: "Nova", language: "en-US", voice_type: "rapid" },
  { uuid: "07c1d6b5", name: "Olga", language: "en-US", voice_type: "professional" },
  { uuid: "ef49f972", name: "Olivia", language: "en-US", voice_type: "professional" },
  { uuid: "33eecc17", name: "Primrose", language: "en-US", voice_type: "professional" },
  { uuid: "19eae884", name: "Radio Nikole", language: "en-US", voice_type: "professional" },
  { uuid: "e28236ee", name: "Samantha", language: "en-US", voice_type: "professional" },
  { uuid: "af72c1ac", name: "Siobhan", language: "en-US", voice_type: "professional" },
  { uuid: "adb84c77", name: "Tanja", language: "en-US", voice_type: "professional" },
  { uuid: "f453b918", name: "Vicky", language: "en-US", voice_type: "professional" },
  { uuid: "1ff0045f", name: "Vivian", language: "en-US", voice_type: "professional" },
  { uuid: "f2906c4a", name: "Willow (Whispering)", language: "en-US", voice_type: "professional" },
  { uuid: "c815cd7a", name: "Willow II (Whispering)", language: "en-US", voice_type: "professional" },
  { uuid: "00b1fd4e", name: "Beatrice Pendergast", language: "en-GB", voice_type: "professional" },
  { uuid: "33e64cd2", name: "Paula J", language: "en-GB", voice_type: "professional" },
];
