//! Tables for the unit tests: the embedded ones change often, and no test shall depend on their rows.

use crate::tables::Files;

pub(crate) const FILES: Files = Files {
    country: "key,Country.v
american,United States
cuba,Cuba
cuban,Cuba
dominican,Dominican Republic
ecuador,Ecuador
ecuadorian,Ecuador
honduran,Honduras
honduras,Honduras
nicaragua,Nicaragua
nicaraguan,Nicaragua
spanish,Spain
sri lanka,Sri Lanka
united states,United States
us,United States
usa,United States
",
    strength: "key,CigarStrength.v
full,strong
kräftig,strong
medium,medium
medium full,medium-to-strong
medium plus,medium-to-strong
meidum,medium
mellow,mild
",
    tobacco: "key,type,v
connecticut,CigarTobaccoLeafType,Connecticut
connecticut shade,CigarTobaccoLeafType,Connecticut Shade
corojo,CigarTobaccoLeafType,Corojo
corojo 99,CigarTobaccoLeafType,Corojo 99
criollo 98,CigarTobaccoLeafType,Criollo 98
cuban seed,CigarTobaccoLeafType,Cuban Seed
ems,CigarTobaccoProperty,EMS
habano,CigarTobaccoLeafType,Habano
ligero,CigarTobaccoProperty,Ligero
long,CigarTobaccoProperty,Long Filler
maduro,CigarTobaccoProperty,Maduro
natural,CigarTobaccoProperty,Natural
short filler,CigarShortfiller,
",
    vitola: "key,Vitola.v
belicoso,Belicoso
churchill,Churchill
corona,Corona
perfecto,Perfecto
petite corona,Petit Corona
robusto,Robusto
toro,Toro
toro grande,Toro Grande
",
    flavor: "key,type,v
and earth,Flavor,Earth
coffee,Flavor,Coffee
creamy spices,Flavor,Cream; Spice
earth,Flavor,Earth
earthy,Flavor,Earth
holz,Flavor,Wood
infused,Flavored,
kaffee,Flavor,Coffee
süß,Flavor,Sweet
sweet tip,Flavored,
wood,Flavor,Wood
woody,Flavor,Wood
",
    brands: "CigarBrand.v,products,CigarBrandGroup.v
1502,119,1502
1502 Cigars,9,1502
Cachitos By 1502,2,1502
Cigar Samplers,1,
La Hoja Cigar Co.,3,La Hoja
",
};
