//! Period name pools (16th-18th century) for generals, per nation. `suggest_name` proposes a
//! name; the UI lets the player edit it before confirming.

use super::nations::Nation;
use super::{mix, Rng};

pub struct NamePool {
    pub first: &'static [&'static str],
    pub last: &'static [&'static str],
    /// Joiner between first and last name (e.g. " de " is part of the surname list instead).
    pub sep: &'static str,
}

const SPAIN_FIRST: [&str; 40] = [
    "Alonso", "Diego", "Juan", "Pedro", "Francisco", "Hernando", "Gonzalo", "Rodrigo", "Luis", "Fernando", "Álvaro", "Martín", "Sebastián",
    "Cristóbal", "Andrés", "Gaspar", "Baltasar", "Melchor", "Tomás", "Lorenzo", "Bernardino", "Íñigo", "García", "Lope", "Sancho", "Esteban",
    "Gabriel", "Jerónimo", "Antonio", "Miguel", "Felipe", "Vasco", "Hernán", "Bartolomé", "Agustín", "Nicolás", "Ambrosio", "Ignacio",
    "Mateo", "Domingo",
];
const SPAIN_LAST: [&str; 40] = [
    "de Alvarado", "de Mendoza", "Cortés", "Pizarro", "de Soto", "de Valdivia", "de Toledo", "Ponce de León", "de Oñate", "de Avilés",
    "de Zúñiga", "Velázquez", "de Guzmán", "de Córdoba", "Núñez", "de Almagro", "de Legazpi", "de Urdaneta", "Fajardo", "de Bazán",
    "de Mercado", "de Ulloa", "Osorio", "de Quesada", "de Orellana", "Coronado", "de Garay", "de Losada", "de Ayala", "de Vargas",
    "de Sandoval", "Manrique", "de la Cerda", "Enríquez", "de Castro", "Pimentel", "de Haro", "Carrillo", "de Benavides", "de Narváez",
];
const PORTUGAL_FIRST: [&str; 40] = [
    "Afonso", "Duarte", "João", "Pedro", "Vasco", "Bartolomeu", "Fernão", "Diogo", "Álvaro", "Gonçalo", "Martim", "Nuno", "Rui",
    "Estêvão", "Francisco", "Jorge", "Lourenço", "Manuel", "Tristão", "Simão", "Henrique", "Cristóvão", "Garcia", "Gaspar", "Paulo",
    "António", "Luís", "Brás", "Aires", "Lopo", "Salvador", "Jerónimo", "Mem", "Tomé", "Matias", "Gil", "Sebastião", "Baltasar",
    "Domingos", "Belchior",
];
const PORTUGAL_LAST: [&str; 40] = [
    "de Albuquerque", "da Gama", "Cabral", "de Almeida", "Dias", "de Magalhães", "Coutinho", "de Sousa", "Pereira", "de Noronha",
    "de Meneses", "da Cunha", "de Castro", "Correia", "Pacheco", "de Melo", "Barreto", "Soares", "de Brito", "Mascarenhas",
    "de Ataíde", "Teles", "de Sá", "Botelho", "Cardoso", "de Lemos", "Pinto", "Lobo", "de Azevedo", "Freire", "de Vasconcelos",
    "Moniz", "Gomes", "de Távora", "Henriques", "Furtado", "de Mendonça", "Rebelo", "Carvalho", "da Silveira",
];
const BRITAIN_FIRST: [&str; 40] = [
    "John", "William", "Thomas", "Richard", "Henry", "Edward", "Robert", "George", "James", "Charles", "Francis", "Walter", "Humphrey",
    "Ralph", "Nathaniel", "Samuel", "Edmund", "Gilbert", "Miles", "Christopher", "Anthony", "Hugh", "Roger", "Lionel", "Matthew",
    "Benjamin", "Jonathan", "Josiah", "Jeffery", "Peregrine", "Arthur", "Philip", "Simon", "Stephen", "Nicholas", "Oliver", "Isaac",
    "Andrew", "Daniel", "Martin",
];
const BRITAIN_LAST: [&str; 40] = [
    "Drake", "Raleigh", "Gilbert", "Grenville", "Hawkins", "Smith", "Standish", "Winthrop", "Dudley", "Howard", "Cavendish", "Frobisher",
    "Monck", "Wolfe", "Amherst", "Braddock", "Clive", "Gage", "Howe", "Abercromby", "Forbes", "Bouquet", "Monckton", "Murray",
    "Townshend", "Stanwix", "Prideaux", "Johnson", "Carleton", "Burgoyne", "Clinton", "Cornwallis", "Pepperrell", "Oglethorpe",
    "Vernon", "Wentworth", "Barrington", "Fairfax", "Fenwick", "Hale",
];
const FRANCE_FIRST: [&str; 40] = [
    "Jacques", "Samuel", "Pierre", "Louis", "François", "Jean", "Antoine", "Charles", "Henri", "Claude", "Nicolas", "René", "Guillaume",
    "Michel", "Philippe", "Étienne", "Paul", "Jean-Baptiste", "Joseph", "Gaspard", "Honoré", "Armand", "Bertrand", "Olivier", "Raymond",
    "Denis", "Thomas", "Gabriel", "Marc", "Vincent", "Hector", "Lucien", "Théodore", "Gilles", "Mathieu", "Simon", "Augustin",
    "Isaac", "Robert", "Daniel",
];
const FRANCE_LAST: [&str; 40] = [
    "Cartier", "de Champlain", "de Montcalm", "de Frontenac", "de La Salle", "d'Iberville", "de Bienville", "de Lévis", "de Vaudreuil",
    "de Tracy", "de Courcelle", "de Callières", "de Denonville", "de Beaujeu", "de Bougainville", "de Villiers", "de Contrecœur",
    "Dieskau", "de Bourlamaque", "de Ramezay", "de Repentigny", "de Longueuil", "Le Moyne", "de Joncaire", "de Langlade", "de La Galissonière",
    "de Ligneris", "de Saint-Ours", "de Boishébert", "de Beauharnois", "Duquesne", "de La Corne", "de Lorimier", "de Noyan",
    "de Ville-Marie", "de Maisonneuve", "de Roberval", "de Monts", "de Poutrincourt", "d'Aulnay",
];
const DUTCH_FIRST: [&str; 40] = [
    "Pieter", "Jan", "Willem", "Cornelis", "Hendrick", "Abraham", "Jacob", "Adriaen", "Dirck", "Gerrit", "Claes", "Joris", "Maarten",
    "Frans", "Johannes", "Reynier", "Arent", "Wouter", "Evert", "Lucas", "Jochem", "Govert", "Floris", "Michiel", "Paulus", "Rutger",
    "Sybrant", "Teunis", "Barent", "Harmen", "Isaac", "Joost", "Lambert", "Matthijs", "Nicolaes", "Oloff", "Philip", "Roelof",
    "Steven", "Volckert",
];
const DUTCH_LAST: [&str; 40] = [
    "Stuyvesant", "Minuit", "van Rensselaer", "Coen", "van Diemen", "Tasman", "de Ruyter", "Tromp", "Heyn", "van Riebeeck", "Kieft",
    "van Twiller", "de Witt", "van der Donck", "Schuyler", "van Cortlandt", "Evertsen", "van Ghent", "Banckert", "de With", "Maetsuycker",
    "van Goens", "Speelman", "Camphuys", "Rijckloff", "van Noort", "Houtman", "Spilbergen", "Mauritsz", "Block", "Krol", "Verhulst",
    "Steendam", "van Brugh", "Beekman", "de Peyster", "Bayard", "Ten Broeck", "van Dyck", "Roosevelt",
];
const NATIVE_FIRST: [&str; 12] = ["Tecumseh", "Pontiac", "Metacom", "Tupac", "Cuauhtémoc", "Lautaro", "Caupolicán", "Opechancanough", "Powhatan", "Joseph", "Hendrick", "Tamanend"];
const NATIVE_LAST: [&str; 6] = ["of the River", "of the Hills", "Swift Arrow", "Grey Wolf", "Red Hawk", "Stone Bear"];

pub fn pool(n: Nation) -> NamePool {
    match n {
        Nation::Spain => NamePool { first: &SPAIN_FIRST, last: &SPAIN_LAST, sep: " " },
        Nation::Portugal => NamePool { first: &PORTUGAL_FIRST, last: &PORTUGAL_LAST, sep: " " },
        Nation::Britain => NamePool { first: &BRITAIN_FIRST, last: &BRITAIN_LAST, sep: " " },
        Nation::France => NamePool { first: &FRANCE_FIRST, last: &FRANCE_LAST, sep: " " },
        Nation::Dutch => NamePool { first: &DUTCH_FIRST, last: &DUTCH_LAST, sep: " " },
        Nation::Natives => NamePool { first: &NATIVE_FIRST, last: &NATIVE_LAST, sep: " " },
    }
}

/// Suggest a general's name for a nation, avoiding names already in `used`. Deterministic in `seed`.
pub fn suggest_name(n: Nation, seed: u64, used: &[String]) -> String {
    let p = pool(n);
    let mut rng = Rng::new(mix(seed ^ 0x6E61_6D65));
    for attempt in 0..200 {
        let f = p.first[rng.below(p.first.len() as u64) as usize];
        let l = p.last[rng.below(p.last.len() as u64) as usize];
        let name = format!("{f}{}{l}", p.sep);
        if !used.iter().any(|u| *u == name) || attempt == 199 {
            return name;
        }
    }
    unreachable!()
}
