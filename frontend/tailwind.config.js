const stock = require('tailwindcss/colors');
const { FAMILIES, SHADES, BRAND_BLUE } = require('./scripts/palette-families');

// Every shade reads a CSS variable from src/app/palette.css, which has one
// set of values for light mode and one for dark mode.
const themed = {};
// Solid fills from 400 up (buttons, badges, dark tooltips) usually carry white
// text, so as backgrounds they keep their light-mode colour in both themes.
const fixedFills = {};
for (const family of FAMILIES) {
  themed[family] = {};
  fixedFills[family] = {};
  for (const shade of SHADES) {
    themed[family][shade] = `rgb(var(--c-${family}-${shade}) / <alpha-value>)`;
    if (shade >= 400) fixedFills[family][shade] = (family === 'blue' ? BRAND_BLUE : stock[family])[shade];
  }
}

/** @type {import('tailwindcss').Config} */
module.exports = {
    darkMode: ['class'],
    content: [
    './src/pages/**/*.{js,ts,jsx,tsx,mdx}',
    './src/components/**/*.{js,ts,jsx,tsx,mdx}',
    './src/app/**/*.{js,ts,jsx,tsx,mdx}',
  ],
  theme: {
  	extend: {
  		fontFamily: {
  			sans: [
  				'var(--font-source-sans-3)'
  			]
  		},
  		// Glass surfaces: neutral backgrounds are translucent so the window
  		// backdrop shows through. Text and border colours are untouched.
  		backgroundColor: {
  			...fixedFills,
  			white: 'rgb(var(--glass-white))',
  			background: 'hsl(var(--background) / var(--glass-background-alpha))',
  			popover: 'hsl(var(--popover) / 0.9)',
  			card: 'hsl(var(--card) / 0.6)',
  			gray: {
  				...fixedFills.gray,
  				50: 'rgb(var(--glass-gray-50))',
  				100: 'rgb(var(--glass-gray-100))',
  				200: 'rgb(var(--glass-gray-200))',
  				300: 'rgb(var(--glass-gray-300))'
  			}
  		},
  		colors: {
  			// Brand accent replaces the stock blue scale (see scripts/palette-families.js).
  			...themed,
  			background: 'hsl(var(--background))',
  			foreground: 'hsl(var(--foreground))',
  			border: 'hsl(var(--border))',
  			input: 'hsl(var(--input))',
  			ring: 'hsl(var(--ring))',
  			primary: {
  				DEFAULT: 'hsl(var(--primary))',
  				foreground: 'hsl(var(--primary-foreground))'
  			},
  			secondary: {
  				DEFAULT: 'hsl(var(--secondary))',
  				foreground: 'hsl(var(--secondary-foreground))'
  			},
  			tertiary: '#64748b',
  			card: {
  				DEFAULT: 'hsl(var(--card))',
  				foreground: 'hsl(var(--card-foreground))'
  			},
  			popover: {
  				DEFAULT: 'hsl(var(--popover))',
  				foreground: 'hsl(var(--popover-foreground))'
  			},
  			muted: {
  				DEFAULT: 'hsl(var(--muted))',
  				foreground: 'hsl(var(--muted-foreground))'
  			},
  			accent: {
  				DEFAULT: 'hsl(var(--accent))',
  				foreground: 'hsl(var(--accent-foreground))'
  			},
  			destructive: {
  				DEFAULT: 'hsl(var(--destructive))',
  				foreground: 'hsl(var(--destructive-foreground))'
  			},
  			chart: {
  				'1': 'hsl(var(--chart-1))',
  				'2': 'hsl(var(--chart-2))',
  				'3': 'hsl(var(--chart-3))',
  				'4': 'hsl(var(--chart-4))',
  				'5': 'hsl(var(--chart-5))'
  			}
  		},
  		borderRadius: {
  			lg: 'var(--radius)',
  			md: 'calc(var(--radius) - 2px)',
  			sm: 'calc(var(--radius) - 4px)'
  		},
  		keyframes: {
  			'accordion-down': {
  				from: {
  					height: '0'
  				},
  				to: {
  					height: 'var(--radix-accordion-content-height)'
  				}
  			},
  			'accordion-up': {
  				from: {
  					height: 'var(--radix-accordion-content-height)'
  				},
  				to: {
  					height: '0'
  				}
  			}
  		},
  		animation: {
  			'accordion-down': 'accordion-down 0.2s ease-out',
  			'accordion-up': 'accordion-up 0.2s ease-out'
  		}
  	}
  },
  plugins: [
    require("tailwindcss-animate"),
    require("@tailwindcss/typography"),
    require("@tailwindcss/container-queries"),
  ],
}