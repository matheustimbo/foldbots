import 'package:foldbots_client/foldbots_client.dart';

/// What the parts of a face are called.
///
/// STAND-IN for the names that `packages/foldies` has in `ptBR`, word for word: they are to come from
/// `packages/foldies_flutter`, as the options themselves.
enum FacePart {
  shape('Forma'),
  eyes('Olhos'),
  mouth('Boca'),
  cheek('Extra');

  const FacePart(this.title);
  final String title;
}

const paintTitle = 'Cor';
const temperamentTitle = 'Temperamento';

const shapeNames = {
  ShapeKnown.sheet: 'Folha',
  ShapeKnown.pebble: 'Seixo',
  ShapeKnown.arch: 'Arco',
  ShapeKnown.tent: 'Tenda',
  ShapeKnown.kite: 'Pipa',
  ShapeKnown.ears: 'Orelhas',
  ShapeKnown.drop: 'Gota',
  ShapeKnown.loaf: 'Pão',
};
const eyeNames = {
  EyesKnown.round: 'Ponto',
  EyesKnown.oval: 'Oval',
  EyesKnown.line: 'Traço',
  EyesKnown.moon: 'Meia-lua',
  EyesKnown.block: 'Bloco',
  EyesKnown.wide: 'Largo',
};
const mouthNames = {
  MouthKnown.none: 'Nenhuma',
  MouthKnown.straight: 'Reta',
  MouthKnown.smile: 'Sorriso',
  MouthKnown.smirk: 'Canto',
  MouthKnown.dot: 'Bolinha',
  MouthKnown.frown: 'Séria',
};
const cheekNames = {
  CheekKnown.plain: 'Nada',
  CheekKnown.glasses: 'Óculos',
  CheekKnown.brows: 'Sobrancelha',
  CheekKnown.crease: 'Vinco',
  CheekKnown.band: 'Faixa',
  CheekKnown.spot: 'Pinta',
};

String paintName(BotColorKnown color) => switch (color) {
  .iris => 'Íris',
  .peach => 'Pêssego',
  .mint => 'Menta',
  .sky => 'Céu',
  .leaf => 'Folha',
  .sun => 'Sol',
  .pitanga => 'Pitanga',
  .sand => 'Areia',
  .grape => 'Ardósia',
  .ice => 'Gelo',
};

String temperName(TemperamentKnown temper) => switch (temper) {
  .calm => 'Calmo',
  .shy => 'Tímido',
  .lively => 'Agitado',
  .curious => 'Curioso',
};
