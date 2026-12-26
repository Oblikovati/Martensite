//! The node and provider types of a mesh format, made from its [`RwMeshDeFormat`](super::RwMeshDeFormat).

/// Makes the configuration node and the provider of a mesh format: the node keeps
/// [`RwMeshDeSettings`](crate::rw_mesh::de_mesh::RwMeshDeSettings) and dereferences to it, and the
/// provider runs every transfer through
/// [`rw_mesh_de_transfer`](crate::rw_mesh::de_mesh::rw_mesh_de_transfer). The provider accepts and
/// ignores a work session.
///
/// ```ignore
/// martensite_tkrwmesh::rw_mesh_de_provider!(
///     ThreeMfFormat,
///     De3mfConfigurationNode = "De3mfConfigurationNode",
///     De3mfProvider = "De3mfProvider"
/// );
/// ```
#[macro_export]
macro_rules! rw_mesh_de_provider {
    ($format:ty, $node:ident = $node_name:literal, $provider:ident = $provider_name:literal) => {
        #[doc = concat!("The configuration node of the provider [`", $provider_name, "`].")]
        ///
        /// Publish with `new_configuration_node(Self::default())` or bind its owning handle
        /// before building a provider: a standalone settings value has no owning self.
        #[derive(Default)]
        pub struct $node($crate::rw_mesh::de_mesh::RwMeshDeSettings);
        $crate::__rw_mesh_de_node!($format, $node, $node_name, $provider);
        #[doc = concat!("Transfers the files and streams of the format with the settings of [`", $node_name, "`].")]
        #[derive(Default)]
        pub struct $provider {
            base: $crate::__private::martensite_tkde::de::DeProviderBase,
        }
        $crate::__rw_mesh_de_provider_impl!($format, $node, $provider, $provider_name);
    };
}

/// The node part of [`rw_mesh_de_provider!`]; not for direct use.
#[doc(hidden)]
#[macro_export]
macro_rules! __rw_mesh_de_node {
    ($format:ty, $node:ident, $node_name:literal, $provider:ident) => {
        impl std::ops::Deref for $node {
            type Target = $crate::rw_mesh::de_mesh::RwMeshDeSettings;
            fn deref(&self) -> &Self::Target {
                &self.0
            }
        }
        impl $node {
            /// Default settings; `Node::new()`.
            pub fn new() -> Self {
                Self::default()
            }
            /// Copies settings into independent state; `Node::copied_from(&node)`.
            pub fn copied_from(source: &Self) -> Self {
                Self($crate::rw_mesh::de_mesh::RwMeshDeSettings::copied_from(&source.0))
            }
            /// Updates defined resource values; `node.load(&context)`.
            pub fn load(&self, context: &$crate::__private::martensite_tkde::de::DeConfigurationContext) -> bool {
                self.0.load::<$format>(context)
            }
            /// Serializes the complete commented resource; `let text = node.save();`.
            pub fn save(&self) -> $crate::__private::martensite_tkernel::tcollection::AsciiString {
                self.0.save::<$format>()
            }
            /// Recognizes the first bytes of a file of the format; `node.check_content(Some(bytes))`.
            pub fn check_content(&self, buffer: Option<&[u8]>) -> bool {
                buffer.is_some_and(<$format as $crate::rw_mesh::de_mesh::RwMeshDeFormat>::check_content)
            }
            /// Lists supported file suffixes; `node.get_extensions()`.
            pub fn get_extensions(
                &self,
            ) -> $crate::__private::martensite_tkernel::ncollection::List<$crate::__private::martensite_tkernel::tcollection::AsciiString> {
                $crate::rw_mesh::de_mesh::RwMeshDeSettings::extensions::<$format>()
            }
        }
        $crate::__private::martensite_tkernel::impl_transient!($node, $node_name, dyn $crate::__private::martensite_tkde::de::DeConfigurationNode, interfaces: [dyn $crate::__private::martensite_tkde::de::DeConfigurationNode]);
        impl $crate::__private::martensite_tkde::de::DeConfigurationNode for $node {
            fn configuration_node_base(&self) -> &$crate::__private::martensite_tkde::de::DeConfigurationNodeBase {
                self.0.configuration_node_base()
            }
            fn load(
                &self,
                resource: &$crate::__private::martensite_tkernel::standard::Handle<$crate::__private::martensite_tkde::de::DeConfigurationContext>,
            ) -> Result<bool, $crate::__private::martensite_tkernel::standard::Failure> {
                let context = $crate::__private::martensite_tkde::de::live(resource, concat!($node_name, "::Load"))?;
                Ok(Self::load(self, context))
            }
            fn save(&self) -> $crate::__private::martensite_tkernel::tcollection::AsciiString {
                Self::save(self)
            }
            fn copy(&self) -> $crate::__private::martensite_tkernel::standard::Handle<dyn $crate::__private::martensite_tkde::de::DeConfigurationNode> {
                $crate::__private::martensite_tkde::de::new_configuration_node(Self::copied_from(self)).cast()
            }
            fn build_provider(&self) -> $crate::__private::martensite_tkernel::standard::Handle<dyn $crate::__private::martensite_tkde::de::DeProvider> {
                // A later Load and every provider must observe this same node.
                let node = self.0.configuration_node_base().this().expect(concat!(
                    $node_name,
                    "::BuildProvider: unbound node; expected new_configuration_node or DeWrapper::bind before the factory call"
                ));
                $crate::__private::martensite_tkernel::standard::Handle::new($provider::with_node(&node)).cast()
            }
            fn get_format(&self) -> $crate::__private::martensite_tkernel::tcollection::AsciiString {
                <$format as $crate::rw_mesh::de_mesh::RwMeshDeFormat>::FORMAT.into()
            }
            fn get_vendor(&self) -> $crate::__private::martensite_tkernel::tcollection::AsciiString {
                "Martensite".into()
            }
            fn get_extensions(&self) -> $crate::__private::martensite_tkernel::ncollection::List<$crate::__private::martensite_tkernel::tcollection::AsciiString> {
                Self::get_extensions(self)
            }
            fn is_import_supported(&self) -> bool {
                true
            }
            fn is_export_supported(&self) -> bool {
                true
            }
            fn is_stream_supported(&self) -> bool {
                true
            }
            fn check_content(
                &self,
                buffer: &$crate::__private::martensite_tkernel::standard::Handle<$crate::__private::martensite_tkernel::ncollection::Buffer>,
            ) -> bool {
                Self::check_content(self, buffer.get().map($crate::__private::martensite_tkernel::ncollection::Buffer::as_slice))
            }
        }
    };
}

/// One transfer method of the provider; not for direct use.
#[doc(hidden)]
#[macro_export]
macro_rules! __rw_mesh_de_transfer_method {
    ($format:ty, $node:ident, $name:ident, $session:ident, $input:ident: $input_type:ty, $output:ident: $output_type:ty, $request:expr) => {
        fn $name(
            &self,
            $input: $input_type,
            $output: $output_type,
            progress: &$crate::__private::martensite_tkernel::message::ProgressRange<'_>,
        ) -> Result<bool, $crate::__private::martensite_tkernel::standard::Failure> {
            let Some(request) = $request else {
                return Ok(false);
            };
            $crate::rw_mesh::de_mesh::rw_mesh_de_transfer::<$format, $node>(
                &self.get_node(),
                request,
                progress,
            )
        }
        fn $session(
            &self,
            $input: $input_type,
            $output: $output_type,
            _work_session: &mut $crate::__private::martensite_tkde::de::DeWorkSession,
            progress: &$crate::__private::martensite_tkernel::message::ProgressRange<'_>,
        ) -> Result<bool, $crate::__private::martensite_tkernel::standard::Failure> {
            self.$name($input, $output, progress)
        }
    };
}

/// The provider part of [`rw_mesh_de_provider!`]; not for direct use.
#[doc(hidden)]
#[macro_export]
macro_rules! __rw_mesh_de_provider_impl {
    ($format:ty, $node:ident, $provider:ident, $provider_name:literal) => {
        impl $provider {
            /// A provider without a node, for `set_node`; `Provider::new()`.
            pub fn new() -> Self {
                Self::default()
            }
            /// A provider on a node, keeping that node rather than a copy;
            /// `Provider::with_node(&node)`.
            pub fn with_node(
                node: &$crate::__private::martensite_tkernel::standard::Handle<dyn $crate::__private::martensite_tkde::de::DeConfigurationNode>,
            ) -> Self {
                Self {
                    base: $crate::__private::martensite_tkde::de::DeProviderBase::with_node(node),
                }
            }
        }
        $crate::__private::martensite_tkernel::impl_transient!($provider, $provider_name, dyn $crate::__private::martensite_tkde::de::DeProvider, interfaces: [dyn $crate::__private::martensite_tkde::de::DeProvider]);
        impl $crate::__private::martensite_tkde::de::DeProvider for $provider {
            fn provider_base(&self) -> &$crate::__private::martensite_tkde::de::DeProviderBase {
                &self.base
            }
            fn get_format(&self) -> $crate::__private::martensite_tkernel::tcollection::AsciiString {
                <$format as $crate::rw_mesh::de_mesh::RwMeshDeFormat>::FORMAT.into()
            }
            fn get_vendor(&self) -> $crate::__private::martensite_tkernel::tcollection::AsciiString {
                "Martensite".into()
            }
            $crate::__rw_mesh_de_transfer_method!($format, $node, read_document, read_document_with_session,
                path: &$crate::__private::martensite_tkernel::tcollection::AsciiString,
                document: &$crate::__private::martensite_tkernel::standard::Handle<$crate::__private::martensite_tklcaf::tdoc_std::TDocStdDocument>,
                Some($crate::rw_mesh::de_mesh::RwMeshDeRequest::ReadDocument($crate::rw_mesh::de_mesh::RwMeshDeSource::File(path), document)));
            $crate::__rw_mesh_de_transfer_method!($format, $node, write_document, write_document_with_session,
                path: &$crate::__private::martensite_tkernel::tcollection::AsciiString,
                document: &$crate::__private::martensite_tkernel::standard::Handle<$crate::__private::martensite_tklcaf::tdoc_std::TDocStdDocument>,
                Some($crate::rw_mesh::de_mesh::RwMeshDeRequest::WriteDocument($crate::rw_mesh::de_mesh::RwMeshDeTarget::File(path), document)));
            $crate::__rw_mesh_de_transfer_method!($format, $node, read_document_streams, read_document_streams_with_session,
                streams: &mut $crate::__private::martensite_tkde::de::DeProviderReadStreamList<'_>,
                document: &$crate::__private::martensite_tkernel::standard::Handle<$crate::__private::martensite_tklcaf::tdoc_std::TDocStdDocument>,
                $crate::rw_mesh::de_mesh::RwMeshDeSource::from_streams(streams).map(|source| $crate::rw_mesh::de_mesh::RwMeshDeRequest::ReadDocument(source, document)));
            $crate::__rw_mesh_de_transfer_method!($format, $node, write_document_streams, write_document_streams_with_session,
                streams: &mut $crate::__private::martensite_tkde::de::DeProviderWriteStreamList<'_>,
                document: &$crate::__private::martensite_tkernel::standard::Handle<$crate::__private::martensite_tklcaf::tdoc_std::TDocStdDocument>,
                $crate::rw_mesh::de_mesh::RwMeshDeTarget::from_streams(streams).map(|target| $crate::rw_mesh::de_mesh::RwMeshDeRequest::WriteDocument(target, document)));
            $crate::__rw_mesh_de_transfer_method!($format, $node, read_shape, read_shape_with_session,
                path: &$crate::__private::martensite_tkernel::tcollection::AsciiString,
                shape: &mut $crate::__private::martensite_tkbrep::topods::Shape,
                Some($crate::rw_mesh::de_mesh::RwMeshDeRequest::ReadShape($crate::rw_mesh::de_mesh::RwMeshDeSource::File(path), shape)));
            $crate::__rw_mesh_de_transfer_method!($format, $node, write_shape, write_shape_with_session,
                path: &$crate::__private::martensite_tkernel::tcollection::AsciiString,
                shape: &$crate::__private::martensite_tkbrep::topods::Shape,
                Some($crate::rw_mesh::de_mesh::RwMeshDeRequest::WriteShape($crate::rw_mesh::de_mesh::RwMeshDeTarget::File(path), shape)));
            $crate::__rw_mesh_de_transfer_method!($format, $node, read_shape_streams, read_shape_streams_with_session,
                streams: &mut $crate::__private::martensite_tkde::de::DeProviderReadStreamList<'_>,
                shape: &mut $crate::__private::martensite_tkbrep::topods::Shape,
                $crate::rw_mesh::de_mesh::RwMeshDeSource::from_streams(streams).map(|source| $crate::rw_mesh::de_mesh::RwMeshDeRequest::ReadShape(source, shape)));
            $crate::__rw_mesh_de_transfer_method!($format, $node, write_shape_streams, write_shape_streams_with_session,
                streams: &mut $crate::__private::martensite_tkde::de::DeProviderWriteStreamList<'_>,
                shape: &$crate::__private::martensite_tkbrep::topods::Shape,
                $crate::rw_mesh::de_mesh::RwMeshDeTarget::from_streams(streams).map(|target| $crate::rw_mesh::de_mesh::RwMeshDeRequest::WriteShape(target, shape)));
        }
    };
}
