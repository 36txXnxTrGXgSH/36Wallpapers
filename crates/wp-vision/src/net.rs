//! Exécution d'un réseau ONNX sur le processeur.

use std::path::Path;
use std::sync::Arc;

use tract_onnx::prelude::*;

use crate::VisionError;
use crate::models::Model;

/// Réseau prêt pour une taille d'entrée donnée.
pub struct Net {
    model: Model,
    shape: [usize; 4],
    plan: Arc<TypedRunnableModel>,
}

impl std::fmt::Debug for Net {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Net({:?}, {:?})", self.model, self.shape)
    }
}

impl Net {
    pub fn load(dir: &Path, model: Model, shape: [usize; 4]) -> Result<Self, VisionError> {
        let path = dir.join(model.file());
        if !path.is_file() {
            return Err(VisionError::Missing(path));
        }
        let plan = || -> TractResult<Arc<TypedRunnableModel>> {
            // Certains fichiers annoncent des tailles que le moteur recalcule mieux seul.
            tract_onnx::onnx()
                .with_ignore_output_shapes(true)
                .with_ignore_value_info(true)
                .model_for_path(&path)?
                .with_input_fact(0, f32::fact(shape).into())?
                .into_optimized()?
                .into_runnable()
        };
        Ok(Self {
            model,
            shape,
            plan: plan().map_err(|e| fail(model, &e))?,
        })
    }

    /// Calcule toutes les sorties, à plat.
    pub fn run(&self, input: Vec<f32>) -> Result<Vec<Vec<f32>>, VisionError> {
        let go = || -> TractResult<Vec<Vec<f32>>> {
            let input = Tensor::from_shape(&self.shape, &input)?;
            self.plan
                .run(tvec!(input.into()))?
                .iter()
                .map(|out| {
                    let out = out.cast_to::<f32>()?;
                    Ok(out.to_plain_array_view::<f32>()?.iter().copied().collect())
                })
                .collect()
        };
        go().map_err(|e| fail(self.model, &e))
    }
}

fn fail(model: Model, err: &TractError) -> VisionError {
    VisionError::Model {
        name: model.file(),
        reason: format!("{err:#}"),
    }
}
