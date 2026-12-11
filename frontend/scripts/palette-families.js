// Shared by make-palette.js and tailwind.config.js.
const FAMILIES = ['gray', 'neutral', 'slate', 'red', 'orange', 'amber', 'yellow', 'green', 'emerald', 'sky', 'blue', 'indigo', 'violet', 'purple'];
const SHADES = [50, 100, 200, 300, 400, 500, 600, 700, 800, 900, 950];
// The brand accent, which replaces Tailwind's stock blue.
const BRAND_BLUE = {
  50: '#eef1ff', 100: '#e0e5ff', 200: '#c7cfff', 300: '#a3afff', 400: '#8090ff', 500: '#667aff',
  600: '#5566f5', 700: '#4650d8', 800: '#3b43ae', 900: '#353d89', 950: '#212552',
};
module.exports = { FAMILIES, SHADES, BRAND_BLUE };
